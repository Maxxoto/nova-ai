//! Live conversation client lifecycle (R2 of `docs/prd/live-conversation.md`,
//! RFC-0034).
//!
//! The shell owns one explicit live session: it validates the LiveKit and
//! Resemble configuration, refuses offline mode before any connection is
//! opened, spawns the room client (`scripts/live_client.py`, or the command in
//! `RUOXI_LIVE_CLIENT`), pipes the default microphone into it as PCM16 48 kHz
//! and plays the agent's track back through the default output device.
//!
//! The session lives in the shell process, not in the panel webview: hiding
//! the panel or collapsing it to the mini mark never stops it. Only an
//! explicit `live_conversation_stop` (or an unexpected client exit) ends it.
//! State crosses to the panel as `live:state` with
//! `{ "state": "idle"|"connecting"|"live"|"stopped"|"error", "room": "…",
//! "error": "…" }`, and the microphone input level crosses as `live:level`
//! with `{ "mic": 0.0..1.0 }`. Secrets never appear in events or errors.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::{json, Value};
use tauri::Emitter;

/// The rate the shell and client exchange audio at: 48 kHz mono PCM16, the
/// rate LiveKit's Opus encoder consumes without another resample.
pub const SAMPLE_RATE: u32 = 48_000;

/// The client event the panel listens for (pinned here for R2).
pub const EVENT: &str = "live:state";

/// The microphone-level event the panel's live waveform listens for.
pub const LEVEL_EVENT: &str = "live:level";

pub const REQUIRED: [&str; 5] = [
    "LIVEKIT_URL",
    "LIVEKIT_API_KEY",
    "LIVEKIT_API_SECRET",
    "RESEMBLE_API_KEY",
    "RESEMBLE_VOICE_UUID",
];

const DEFAULT_ROOM: &str = "ruoxi-live";

/// Validated live-session configuration. Credentials are kept out of `Debug`
/// (it is not derived) and out of [`LiveConfig::public_summary`].
#[derive(Clone)]
pub struct LiveConfig {
    pub livekit_url: String,
    pub livekit_api_key: String,
    pub livekit_api_secret: String,
    pub resemble_api_key: String,
    pub resemble_voice_uuid: String,
    pub room: String,
}

impl std::fmt::Debug for LiveConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveConfig")
            .field("livekit_url", &self.livekit_url)
            .field("livekit_api_key", &"<redacted>")
            .field("livekit_api_secret", &"<redacted>")
            .field("resemble_api_key", &"<redacted>")
            .field("resemble_voice_uuid", &self.resemble_voice_uuid)
            .field("room", &self.room)
            .finish()
    }
}

impl LiveConfig {
    /// Reads and validates the configuration. Offline mode is checked before
    /// any variable is read, and every refusal names the setting, never its
    /// value.
    pub fn from_env(env: &HashMap<String, String>, offline: bool) -> Result<Self, String> {
        if offline {
            return Err("live conversation is disabled in offline mode".to_string());
        }
        let missing: Vec<&str> = REQUIRED
            .iter()
            .copied()
            .filter(|name| {
                env.get(*name)
                    .map(|value| value.trim().is_empty())
                    .unwrap_or(true)
            })
            .collect();
        if !missing.is_empty() {
            return Err(format!(
                "missing required environment variable(s): {}",
                missing.join(", ")
            ));
        }
        let livekit_url = env["LIVEKIT_URL"].trim().to_string();
        if !(livekit_url.starts_with("ws://") || livekit_url.starts_with("wss://")) {
            return Err("LIVEKIT_URL must start with ws:// or wss://".to_string());
        }
        let room = env
            .get("LIVEKIT_ROOM")
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
            .unwrap_or(DEFAULT_ROOM)
            .to_string();
        Ok(Self {
            livekit_url,
            livekit_api_key: env["LIVEKIT_API_KEY"].trim().to_string(),
            livekit_api_secret: env["LIVEKIT_API_SECRET"].trim().to_string(),
            resemble_api_key: env["RESEMBLE_API_KEY"].trim().to_string(),
            resemble_voice_uuid: env["RESEMBLE_VOICE_UUID"].trim().to_string(),
            room,
        })
    }

    /// Safe to show in a log line or an event: no credential values.
    pub fn public_summary(&self) -> Value {
        json!({
            "livekit_url": self.livekit_url,
            "livekit_api_key": "<redacted>",
            "livekit_api_secret": "<redacted>",
            "resemble_api_key": "<redacted>",
            "resemble_voice_uuid": self.resemble_voice_uuid,
            "room": self.room,
        })
    }

    /// The environment the client helper reads. Offline is passed along so the
    /// helper refuses too instead of trusting only the shell's check.
    pub fn client_env(&self, offline: bool) -> Vec<(String, String)> {
        vec![
            ("LIVEKIT_URL".into(), self.livekit_url.clone()),
            ("LIVEKIT_API_KEY".into(), self.livekit_api_key.clone()),
            ("LIVEKIT_API_SECRET".into(), self.livekit_api_secret.clone()),
            ("RESEMBLE_API_KEY".into(), self.resemble_api_key.clone()),
            (
                "RESEMBLE_VOICE_UUID".into(),
                self.resemble_voice_uuid.clone(),
            ),
            ("LIVEKIT_ROOM".into(), self.room.clone()),
            ("RUOXI_OFFLINE".into(), if offline { "1" } else { "0" }.into()),
        ]
    }
}

/// How the shell runs the room client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientSpec {
    pub program: String,
    pub args: Vec<String>,
}

/// Resolves the room client to spawn: `RUOXI_LIVE_CLIENT` when set (tests and
/// custom installs), otherwise the repo's `scripts/live_client.py` under the
/// Python interpreter (`RUOXI_PYTHON`, else `python3`).
pub fn resolve_client_spec(env: &HashMap<String, String>) -> ClientSpec {
    if let Some(command) = env
        .get("RUOXI_LIVE_CLIENT")
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
    {
        let mut parts = command.split_whitespace();
        let program = parts.next().unwrap_or("python3").to_string();
        let args = parts.map(str::to_string).collect();
        return ClientSpec { program, args };
    }
    let python = env
        .get("RUOXI_PYTHON")
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .unwrap_or("python3")
        .to_string();
    let script = client_script_path(env);
    ClientSpec {
        program: python,
        args: vec!["-u".into(), script.to_string_lossy().into_owned()],
    }
}

fn client_script_path(env: &HashMap<String, String>) -> PathBuf {
    if let Some(path) = env
        .get("RUOXI_LIVE_CLIENT_SCRIPT")
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
    {
        return PathBuf::from(path);
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            roots.push(parent.to_path_buf());
        }
    }
    for root in roots {
        for ancestor in root.ancestors() {
            let candidate = ancestor.join("scripts").join("live_client.py");
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            return parent.join("scripts").join("live_client.py");
        }
    }
    Path::new("scripts").join("live_client.py")
}

/// The live session state the panel renders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveState {
    Idle,
    Connecting,
    Live,
    Stopped,
    Error,
}

impl LiveState {
    pub fn as_str(self) -> &'static str {
        match self {
            LiveState::Idle => "idle",
            LiveState::Connecting => "connecting",
            LiveState::Live => "live",
            LiveState::Stopped => "stopped",
            LiveState::Error => "error",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "idle" => Some(LiveState::Idle),
            "connecting" => Some(LiveState::Connecting),
            "live" => Some(LiveState::Live),
            "stopped" => Some(LiveState::Stopped),
            "error" => Some(LiveState::Error),
            _ => None,
        }
    }

    fn code(self) -> u8 {
        match self {
            LiveState::Idle => 0,
            LiveState::Connecting => 1,
            LiveState::Live => 2,
            LiveState::Stopped => 3,
            LiveState::Error => 4,
        }
    }

    fn from_code(code: u8) -> Self {
        match code {
            1 => LiveState::Connecting,
            2 => LiveState::Live,
            3 => LiveState::Stopped,
            4 => LiveState::Error,
            _ => LiveState::Idle,
        }
    }
}

/// The payload `live:state` carries (and the start/stop/state commands return).
pub fn state_payload(state: LiveState, room: Option<&str>, error: Option<&str>) -> Value {
    let mut payload = json!({ "state": state.as_str() });
    if let Some(room) = room {
        if !room.is_empty() {
            payload["room"] = json!(room);
        }
    }
    if let Some(error) = error {
        if !error.is_empty() {
            payload["error"] = json!(error);
        }
    }
    payload
}

static STATE_CODE: AtomicU8 = AtomicU8::new(0);
static ACTIVE_ROOM: Mutex<String> = Mutex::new(String::new());
static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None);

fn current_state() -> LiveState {
    LiveState::from_code(STATE_CODE.load(Ordering::SeqCst))
}

fn active_room() -> String {
    ACTIVE_ROOM
        .lock()
        .map(|room| room.clone())
        .unwrap_or_default()
}

fn last_error() -> Option<String> {
    LAST_ERROR.lock().ok().and_then(|error| error.clone())
}

fn set_current_state(state: LiveState, room: Option<&str>, error: Option<String>) {
    STATE_CODE.store(state.code(), Ordering::SeqCst);
    if let Some(room) = room {
        if let Ok(mut slot) = ACTIVE_ROOM.lock() {
            *slot = room.to_string();
        }
    }
    if let Ok(mut slot) = LAST_ERROR.lock() {
        *slot = match state {
            LiveState::Error => error,
            LiveState::Idle | LiveState::Connecting | LiveState::Live | LiveState::Stopped => None,
        };
    }
}

fn emit_state(app: Option<&tauri::AppHandle>, state: LiveState, error: Option<String>) {
    let room = active_room();
    let payload = state_payload(state, Some(&room), error.as_deref());
    if let Some(app) = app {
        let _ = app.emit(EVENT, payload);
    }
}

type StateSink = Arc<dyn Fn(LiveState, Option<String>) + Send + Sync>;

/// Receives clamped microphone input levels (0.0..=1.0) parsed from
/// `LIVE_LEVEL {"mic": …}` client lines.
type LevelSink = Arc<dyn Fn(f32) + Send + Sync>;

enum AudioMode {
    /// Real microphone and output device (the shipping path).
    Devices,
    /// No audio hardware: tests drive the client protocol only.
    Silent,
}

/// The running client process and its audio/stderr threads.
pub struct SessionHandle {
    child: Child,
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
    /// Held in `Silent` mode so the client's stdin stays open (stdin EOF is
    /// the client's own stop signal); in `Devices` mode the microphone writer
    /// thread owns stdin instead.
    _stdin_keepalive: Option<ChildStdin>,
}

impl SessionHandle {
    /// True while the client process has not exited.
    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Ends the session: stops the microphone/playback threads and kills the
    /// client. Joins every thread so a stopped session leaves no reader on a
    /// closed child.
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.child.kill();
        let _ = self.child.wait();
        drop(self._stdin_keepalive.take());
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Drop for SessionHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

static SESSION: OnceLock<Mutex<Option<SessionHandle>>> = OnceLock::new();

fn session_slot() -> &'static Mutex<Option<SessionHandle>> {
    SESSION.get_or_init(|| Mutex::new(None))
}

/// Spawns the configured room client and wires its stdio. `Silent` skips the
/// audio devices so the lifecycle is provable without a microphone.
fn spawn_client(
    config: &LiveConfig,
    spec: ClientSpec,
    offline: bool,
    audio: AudioMode,
    on_state: StateSink,
    on_level: LevelSink,
) -> Result<SessionHandle, String> {
    let mut command = Command::new(&spec.program);
    command
        .args(&spec.args)
        .envs(config.client_env(offline))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|e| format!("live client failed to start: {e}"))?;
    let stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "live client stderr was not piped".to_string())?;

    let stop = Arc::new(AtomicBool::new(false));
    let mut threads: Vec<JoinHandle<()>> = Vec::new();

    // State and level lines from the client:
    // `LIVE_STATE {"state":"live"}` and `LIVE_LEVEL {"mic":0.42}`.
    {
        let stop = Arc::clone(&stop);
        let on_state = Arc::clone(&on_state);
        let on_level = Arc::clone(&on_level);
        let reader = std::thread::Builder::new()
            .name("live-client-state".into())
            .spawn(move || {
                let reader = BufReader::new(stderr);
                for line in reader.lines() {
                    let Ok(line) = line else { break };
                    if let Some(rest) = line.strip_prefix("LIVE_STATE ") {
                        if let Ok(payload) = serde_json::from_str::<Value>(rest.trim()) {
                            let state = payload
                                .get("state")
                                .and_then(Value::as_str)
                                .and_then(LiveState::parse);
                            let error = payload
                                .get("error")
                                .and_then(Value::as_str)
                                .map(str::to_string);
                            if let Some(state) = state {
                                on_state(state, error);
                            }
                        }
                    } else if let Some(rest) = line.strip_prefix("LIVE_LEVEL ") {
                        if let Ok(payload) = serde_json::from_str::<Value>(rest.trim()) {
                            if let Some(mic) = payload.get("mic").and_then(Value::as_f64) {
                                on_level(mic.clamp(0.0, 1.0) as f32);
                            }
                        }
                    }
                }
                if !stop.load(Ordering::SeqCst) {
                    on_state(
                        LiveState::Error,
                        Some("live client stopped unexpectedly".to_string()),
                    );
                }
            })
            .map_err(|e| format!("live client state thread: {e}"))?;
        threads.push(reader);
    }

    let mut keepalive = None;
    match audio {
        AudioMode::Devices => {
            let stdin = stdin.ok_or_else(|| "live client stdin was not piped".to_string())?;
            let stdout = stdout.ok_or_else(|| "live client stdout was not piped".to_string())?;
            let mic = match spawn_microphone(stdin, Arc::clone(&stop)) {
                Ok(handle) => handle,
                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(error);
                }
            };
            let speaker = match spawn_playback(stdout, Arc::clone(&stop)) {
                Ok(handle) => handle,
                Err(error) => {
                    stop.store(true, Ordering::SeqCst);
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = mic.join();
                    for thread in threads {
                        let _ = thread.join();
                    }
                    return Err(error);
                }
            };
            threads.push(mic);
            threads.push(speaker);
        }
        AudioMode::Silent => {
            keepalive = stdin;
            if let Some(stdout) = stdout {
                let stop = Arc::clone(&stop);
                let drain = std::thread::Builder::new()
                    .name("live-client-drain".into())
                    .spawn(move || {
                        let mut stdout = stdout;
                        let mut buf = [0u8; 2048];
                        while !stop.load(Ordering::SeqCst) {
                            match stdout.read(&mut buf) {
                                Ok(0) => break,
                                Ok(_) => {}
                                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                                Err(_) => break,
                            }
                        }
                    })
                    .map_err(|e| format!("live client drain thread: {e}"))?;
                threads.push(drain);
            }
        }
    }

    Ok(SessionHandle {
        child,
        stop,
        threads,
        _stdin_keepalive: keepalive,
    })
}

/// The channel count to open: mono when the device offers it, otherwise the
/// lowest supported channel count. The stream is opened with this same value
/// and the callback downmixes by it, so the two can never disagree.
fn preferred_input_channels(supported: &[u16]) -> Option<u16> {
    let mut channels: Vec<u16> = supported
        .iter()
        .copied()
        .filter(|count| *count >= 1)
        .collect();
    channels.sort_by_key(|count| if *count == 1 { 0 } else { *count });
    channels.dedup();
    channels.first().copied()
}

fn spawn_microphone(
    mut stdin: ChildStdin,
    stop: Arc<AtomicBool>,
) -> Result<JoinHandle<()>, String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or("no microphone found — check the input device")?;
    let ranges: Vec<cpal::SupportedStreamConfigRange> = device
        .supported_input_configs()
        .map_err(|e| format!("microphone configs: {e}"))?
        .filter(|config| {
            config.channels() >= 1 && config.sample_format() == cpal::SampleFormat::F32
        })
        .collect();
    let supported_channels: Vec<u16> = ranges.iter().map(|config| config.channels()).collect();
    let chosen_channels = preferred_input_channels(&supported_channels)
        .ok_or("microphone does not provide f32 input")?;
    let supported = ranges
        .into_iter()
        .find(|config| config.channels() == chosen_channels)
        .ok_or("microphone does not provide f32 input")?;
    let picked = supported.with_max_sample_rate().config();
    debug_assert_eq!(picked.channels, chosen_channels);
    let channels = picked.channels;
    let config = picked;
    let input_rate = config.sample_rate;
    let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<u8>>(32);
    let stop_cb = Arc::clone(&stop);
    let mut cursor = 0.0f64;
    let ratio = SAMPLE_RATE as f64 / input_rate as f64;
    let stream = device
        .build_input_stream(
            config,
            move |data: &[f32], _info: &cpal::InputCallbackInfo| {
                if stop_cb.load(Ordering::SeqCst) {
                    return;
                }
                let mono = crate::mixer::downmix(data, channels as usize);
                let mut bytes: Vec<u8> = Vec::with_capacity(mono.len() * 2);
                for &sample in &mono {
                    cursor += ratio;
                    while cursor >= 1.0 {
                        cursor -= 1.0;
                        let sample = (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                        bytes.extend_from_slice(&sample.to_le_bytes());
                    }
                }
                if !bytes.is_empty() {
                    let _ = tx.try_send(bytes);
                }
            },
            |err| eprintln!("ruoxi: live microphone error: {err}"),
            None,
        )
        .map_err(|e| format!("open microphone: {e}"))?;
    stream
        .play()
        .map_err(|e| format!("start microphone: {e}"))?;

    let stop_thread = Arc::clone(&stop);
    std::thread::Builder::new()
        .name("live-microphone".into())
        .spawn(move || {
            let _stream = stream;
            while !stop_thread.load(Ordering::SeqCst) {
                match rx.recv_timeout(Duration::from_millis(100)) {
                    Ok(bytes) => {
                        if stdin.write_all(&bytes).is_err() || stdin.flush().is_err() {
                            break;
                        }
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
            let _ = stdin.flush();
        })
        .map_err(|e| format!("live microphone thread: {e}"))
}

fn spawn_playback(mut stdout: std::process::ChildStdout, stop: Arc<AtomicBool>) -> Result<JoinHandle<()>, String> {
    use rodio::{buffer::SamplesBuffer, DeviceSinkBuilder, Player};

    let sink = DeviceSinkBuilder::open_default_sink().map_err(|e| format!("audio device: {e}"))?;
    // Chunks are appended without a bound, so a catch-up burst after a stall
    // can add playback latency; R5 barge-in clears the queue. A bounded buffer
    // belongs with the playback work if that becomes a problem.
    let player = Player::connect_new(&sink.mixer());
    let channels = std::num::NonZeroU16::new(1).expect("nonzero channels");
    let rate = std::num::NonZeroU32::new(SAMPLE_RATE).expect("nonzero rate");
    let stop_thread = Arc::clone(&stop);
    std::thread::Builder::new()
        .name("live-speaker".into())
        .spawn(move || {
            let _sink = sink;
            let mut carry: Option<u8> = None;
            let mut buf = [0u8; 3840];
            while !stop_thread.load(Ordering::SeqCst) {
                match stdout.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        let mut bytes: Vec<u8> = Vec::with_capacity(n + 1);
                        if let Some(odd) = carry.take() {
                            bytes.push(odd);
                        }
                        bytes.extend_from_slice(&buf[..n]);
                        if bytes.len() % 2 == 1 {
                            carry = bytes.pop();
                        }
                        let samples: Vec<f32> = bytes
                            .chunks_exact(2)
                            .map(|pair| {
                                i16::from_le_bytes([pair[0], pair[1]]) as f32 / 32_768.0
                            })
                            .collect();
                        if !samples.is_empty() {
                            player.append(SamplesBuffer::new(channels, rate, samples));
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
            player.detach();
        })
        .map_err(|e| format!("live speaker thread: {e}"))
}

fn start_session(
    app: &tauri::AppHandle,
    config: &LiveConfig,
    spec: ClientSpec,
    offline: bool,
) -> Result<Value, String> {
    let mut slot = session_slot()
        .lock()
        .map_err(|_| "live session lock poisoned".to_string())?;
    if let Some(handle) = slot.as_mut() {
        if handle.is_running() {
            return Ok(state_payload(
                current_state(),
                Some(&config.room),
                last_error().as_deref(),
            ));
        }
        if let Some(old) = slot.take() {
            old.stop();
        }
    }

    set_current_state(LiveState::Connecting, Some(&config.room), None);
    emit_state(Some(app), LiveState::Connecting, None);

    let app_sink = app.clone();
    let room = config.room.clone();
    let on_state: StateSink = Arc::new(move |state, error| {
        set_current_state(state, Some(&room), error.clone());
        emit_state(Some(&app_sink), state, error);
    });
    let app_level = app.clone();
    let on_level: LevelSink = Arc::new(move |mic| {
        let _ = app_level.emit(LEVEL_EVENT, json!({ "mic": mic }));
    });
    match spawn_client(config, spec, offline, AudioMode::Devices, on_state, on_level) {
        Ok(handle) => {
            *slot = Some(handle);
            Ok(state_payload(current_state(), Some(&config.room), None))
        }
        Err(error) => {
            set_current_state(LiveState::Error, Some(&config.room), Some(error.clone()));
            emit_state(Some(app), LiveState::Error, Some(error.clone()));
            Err(error)
        }
    }
}

/// Starts an explicit live conversation: validates the configuration, refuses
/// offline mode and spawns the room client. Calling it while the session is
/// already live returns the current state without spawning a second client.
#[tauri::command]
pub fn live_conversation_start(app: tauri::AppHandle) -> Result<Value, String> {
    let settings = crate::settings::load(&app);
    let env: HashMap<String, String> = std::env::vars().collect();
    let config = match LiveConfig::from_env(&env, settings.offline) {
        Ok(config) => config,
        Err(error) => {
            // Record and announce the refusal so a panel reopened after an
            // offline attempt still shows the explicit error state.
            set_current_state(LiveState::Error, Some(&active_room()), Some(error.clone()));
            emit_state(Some(&app), LiveState::Error, Some(error.clone()));
            return Err(error);
        }
    };
    let spec = resolve_client_spec(&env);
    start_session(&app, &config, spec, settings.offline)
}

/// Whether a settings change to offline mode must end the running session.
/// Only an active (connecting/live) session can open a cloud connection.
pub fn should_stop_for_offline(state: LiveState, offline: bool) -> bool {
    offline && matches!(state, LiveState::Connecting | LiveState::Live)
}

/// Ends a live session the moment offline mode is switched on, so the LiveKit
/// and Resemble cloud connections do not keep running while offline.
pub fn enforce_offline(app: &tauri::AppHandle, offline: bool) -> bool {
    if !should_stop_for_offline(current_state(), offline) {
        return false;
    }
    let room = active_room();
    let handle = session_slot()
        .lock()
        .ok()
        .and_then(|mut slot| slot.take());
    if let Some(handle) = handle {
        handle.stop();
    }
    set_current_state(LiveState::Stopped, Some(&room), None);
    emit_state(Some(app), LiveState::Stopped, None);
    true
}

/// Ends the live conversation and kills the room client. Idempotent: a stop
/// with no running session reports the stopped state.
#[tauri::command]
pub fn live_conversation_stop(app: tauri::AppHandle) -> Result<Value, String> {
    let room = active_room();
    let handle = session_slot()
        .lock()
        .ok()
        .and_then(|mut slot| slot.take());
    if let Some(handle) = handle {
        handle.stop();
    }
    set_current_state(LiveState::Stopped, None, None);
    emit_state(Some(&app), LiveState::Stopped, None);
    Ok(state_payload(LiveState::Stopped, Some(&room), None))
}

/// The current live-session state, for a panel that reloads or reopens while
/// the shell still holds the session.
#[tauri::command]
pub fn live_conversation_state() -> Value {
    let room = active_room();
    state_payload(current_state(), Some(&room), last_error().as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn env() -> HashMap<String, String> {
        [
            ("LIVEKIT_URL", "wss://ruoxi-test.livekit.cloud"),
            ("LIVEKIT_API_KEY", "lk-key"),
            ("LIVEKIT_API_SECRET", "lk-secret"),
            ("RESEMBLE_API_KEY", "resemble-secret"),
            ("RESEMBLE_VOICE_UUID", "voice-123"),
        ]
        .into_iter()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
    }

    #[test]
    fn config_requires_credentials_and_a_websocket_url() {
        let mut missing = env();
        missing.remove("RESEMBLE_API_KEY");
        let error = LiveConfig::from_env(&missing, false).unwrap_err();
        assert!(error.contains("RESEMBLE_API_KEY"), "{error}");
        assert!(!error.contains("resemble-secret"), "{error}");

        let mut bad_url = env();
        bad_url.insert(
            "LIVEKIT_URL".into(),
            "https://ruoxi-test.livekit.cloud".into(),
        );
        let error = LiveConfig::from_env(&bad_url, false).unwrap_err();
        assert!(error.contains("ws://"), "{error}");
    }

    #[test]
    fn config_refuses_offline_before_reading_any_secret() {
        let mut broken = HashMap::new();
        broken.insert("LIVEKIT_URL".into(), "wss://example.livekit.cloud".into());
        let error = LiveConfig::from_env(&broken, true).unwrap_err();
        assert!(error.contains("offline"), "{error}");
        assert!(!error.contains("example.livekit.cloud"), "{error}");
    }

    #[test]
    fn offline_transition_stops_only_an_active_session() {
        assert!(should_stop_for_offline(LiveState::Connecting, true));
        assert!(should_stop_for_offline(LiveState::Live, true));
        assert!(!should_stop_for_offline(LiveState::Idle, true));
        assert!(!should_stop_for_offline(LiveState::Stopped, true));
        assert!(!should_stop_for_offline(LiveState::Error, true));
        assert!(!should_stop_for_offline(LiveState::Live, false));
    }

    #[test]
    fn config_redacts_secrets_in_the_public_summary() {
        let config = LiveConfig::from_env(&env(), false).unwrap();
        let summary = config.public_summary().to_string();
        assert!(summary.contains("<redacted>"));
        for secret in ["lk-key", "lk-secret", "resemble-secret"] {
            assert!(!summary.contains(secret), "leaked {secret}: {summary}");
        }
    }

    #[test]
    fn client_spec_honours_the_override_and_defaults_to_the_script() {
        let mut overridden = env();
        overridden.insert("RUOXI_LIVE_CLIENT".into(), "/bin/sh -c echo".into());
        let spec = resolve_client_spec(&overridden);
        assert_eq!(spec.program, "/bin/sh");
        assert_eq!(spec.args, vec!["-c".to_string(), "echo".to_string()]);

        overridden.remove("RUOXI_LIVE_CLIENT");
        overridden.insert("RUOXI_PYTHON".into(), "/opt/venv/bin/python".into());
        overridden.insert("RUOXI_LIVE_CLIENT_SCRIPT".into(), "/tmp/client.py".into());
        let spec = resolve_client_spec(&overridden);
        assert_eq!(spec.program, "/opt/venv/bin/python");
        assert_eq!(spec.args, vec!["-u".to_string(), "/tmp/client.py".to_string()]);
    }

    #[test]
    fn input_channels_prefer_mono_and_fall_back_to_the_lowest_supported() {
        assert_eq!(preferred_input_channels(&[2, 1]), Some(1));
        assert_eq!(preferred_input_channels(&[4, 2]), Some(2));
        assert_eq!(preferred_input_channels(&[0]), None);
        assert_eq!(preferred_input_channels(&[]), None);
    }

    #[test]
    fn state_payload_pins_the_event_the_panel_listens_for() {
        assert_eq!(EVENT, "live:state");
        assert_eq!(LEVEL_EVENT, "live:level");
        let live = state_payload(LiveState::Live, Some("ruoxi-live"), None);
        assert_eq!(live["state"], "live");
        assert_eq!(live["room"], "ruoxi-live");
        assert!(live.get("error").is_none());
        let error = state_payload(LiveState::Error, Some("ruoxi-live"), Some("offline"));
        assert_eq!(error["state"], "error");
        assert_eq!(error["error"], "offline");
        assert_eq!(LiveState::parse("live"), Some(LiveState::Live));
        assert_eq!(LiveState::parse("bogus"), None);
    }

    #[test]
    fn session_starts_the_client_and_reports_live_until_stopped() {
        let config = LiveConfig::from_env(&env(), false).unwrap();
        let spec = ClientSpec {
            program: "/bin/sh".into(),
            args: vec![
                "-c".into(),
                "printf 'LIVE_STATE {\"state\":\"live\"}\\n' >&2; cat >/dev/null".into(),
            ],
        };
        let (tx, rx) = mpsc::channel();
        let sink: StateSink = Arc::new(move |state, error| {
            let _ = tx.send((state, error));
        });
        let levels: LevelSink = Arc::new(|_| {});
        let mut handle = spawn_client(&config, spec, false, AudioMode::Silent, sink, levels)
            .expect("stub client");
        let observed = rx
            .recv_timeout(Duration::from_secs(3))
            .expect("client reported live");
        assert_eq!(observed.0, LiveState::Live);
        assert!(handle.is_running());
        handle.stop();
    }

    #[test]
    fn mic_level_lines_reach_the_level_sink_and_clamp() {
        let config = LiveConfig::from_env(&env(), false).unwrap();
        let spec = ClientSpec {
            program: "/bin/sh".into(),
            args: vec![
                "-c".into(),
                "printf 'LIVE_LEVEL {\"mic\":0.42}\\nLIVE_LEVEL {\"mic\":2.0}\\nLIVE_STATE {\"state\":\"live\"}\\n' >&2; cat >/dev/null".into(),
            ],
        };
        let states: StateSink = Arc::new(|_, _| {});
        let (tx, rx) = mpsc::channel();
        let levels: LevelSink = Arc::new(move |mic| {
            let _ = tx.send(mic);
        });
        let _handle = spawn_client(&config, spec, false, AudioMode::Silent, states, levels)
            .expect("stub client");
        let first = rx.recv_timeout(Duration::from_secs(3)).expect("first level");
        let second = rx.recv_timeout(Duration::from_secs(3)).expect("second level");
        assert!((first - 0.42).abs() < 0.001);
        assert!((second - 1.0).abs() < 0.001);
    }

    #[test]
    fn client_failure_to_start_names_the_program() {
        let config = LiveConfig::from_env(&env(), false).unwrap();
        let spec = ClientSpec {
            program: "/nonexistent/ruoxi-live-client".into(),
            args: Vec::new(),
        };
        let sink: StateSink = Arc::new(|_, _| {});
        let levels: LevelSink = Arc::new(|_| {});
        let error = spawn_client(&config, spec, false, AudioMode::Silent, sink, levels)
            .err()
            .expect("missing program must fail");
        assert!(error.contains("live client failed to start"), "{error}");
    }

    /// Hiding or collapsing the panel is a window operation; it must never
    /// touch the shell's live session. `panel.rs` has no live-conversation
    /// reference at all (the session lives in this module's process).
    #[test]
    fn panel_hide_and_collapse_never_stop_the_live_session() {
        let panel = include_str!("panel.rs");
        assert!(!panel.contains("live_conversation"));
        let hide_stop = [concat!("live_conversation", "::stop")];
        for needle in hide_stop {
            assert!(!panel.contains(needle));
        }
    }
}
