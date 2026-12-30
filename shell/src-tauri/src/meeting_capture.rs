//! A meeting's microphone, and the two ends of one: the start the tray calls and
//! the stop that keeps what was heard.
//!
//! `meeting_recorder` owns a recording and `meeting_session` puts it on disk, but
//! neither of them holds a device: something has to open the microphone, forward
//! what it hears into `meeting_recorder::push_audio`, and let go of it when the
//! meeting ends. This module is that something, in two parts.
//!
//! [`start`] mirrors the device route `voice.rs` already uses — the default input
//! device, f32, downmix to mono, resample to 16 kHz — because a second cpal
//! configuration would be a second set of device bugs. What it does not do is
//! hold anything: the samples leave the callback as one mono 16 kHz block and go
//! straight into `meeting_recorder::push_audio`, which owns the buffer, the
//! windowing and the transcript. Nothing but the forwarder's own channel is held
//! across a callback.
//!
//! [`meeting_start`] is the gap this branch closes: nothing in the app called
//! `MeetingRecorder::start` or `install` before it, so a meeting could only ever
//! be stopped. It installs the recorder under the same store root every other
//! capture command opens, builds the model seam from `voice::transcribe`, and
//! answers the state `meeting_indicator` answers — the tray, the panel and the
//! shortcut all read the recorder, never a copy of it.
//!
//! [`finish`] is the stop's tail: the note the meeting owes the vault, written
//! after the session is closed, with a failure logged rather than raised. A
//! meeting that ends is over even when its note cannot be written — the audio and
//! the transcript are on disk either way, so the note can be written again.
//!
//! Only the microphone is here. The other side of a call (system audio through
//! ScreenCaptureKit) is out of scope by decision, not by accident: R2's tap is
//! still with the owner in `NEEDS-INPUT.md`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, TrySendError};
use std::sync::Arc;
use std::thread::JoinHandle;

use tauri::Emitter;

use crate::meeting_audio::MeetingAudio;
use crate::meeting_recorder::{self, MeetingRecorder, MeetingSources, MeetingState, Transcribe};
use crate::meeting_session::SessionRecord;
use crate::settings;
use crate::system_audio::{self, TapFactory, TapShape};

/// The rule a meeting the person started records under. Detection names a
/// window rule (`meeting::MeetingRule`'s app and title); a meeting started from
/// the tray matched nothing, and saying `manual` is the honest answer the note's
/// front matter repeats.
pub const MANUAL_RULE: &str = "manual";

/// The title a meeting has until the person names it. `meeting_note` has the
/// same fallback, because a section needs a heading either way.
pub const DEFAULT_TITLE: &str = "Meeting";

/// How many blocks the audio thread may queue ahead of the transcript before the
/// capture drops one. The recorder transcribes a window on the audio thread, so
/// a queue that grows without bound would be audio nobody will read: at 16 kHz a
/// block is 100 ms, and 32 of them is three seconds of slack.
const QUEUE_BLOCKS: usize = 32;

/// The system-audio tap one meeting holds, if any.
///
/// A tap is a live ScreenCaptureKit stream: while it is held, a second one on the
/// same display is refused, so releasing it is part of the meeting's lifecycle
/// rather than a tidy-up. Both [`stop`](Self::stop) and `Drop` release it, so no
/// path — a clean stop, an error after a start, a replaced capture — leaves a
/// stream running behind the next meeting's back.
pub struct TapOwner(Option<Box<dyn system_audio::SystemAudioTap>>);

impl TapOwner {
    fn new(tap: Option<Box<dyn system_audio::SystemAudioTap>>) -> Self {
        Self(tap)
    }

    /// Stops and releases the stream. Idempotent: a second stop has nothing left
    /// to release.
    pub fn stop(&mut self) {
        if let Some(tap) = self.0.take() {
            tap.stop();
        }
    }

    /// Whether this meeting is still holding a stream.
    pub fn holds(&self) -> bool {
        self.0.is_some()
    }
}

impl Drop for TapOwner {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The microphone of one recording meeting.
///
/// Dropping it stops the device and joins the forwarder, so a meeting that ended
/// is not still feeding the recorder behind its back. [`stop`](Self::stop) is the
/// same teardown with a wait, for the path that is about to close the session.
pub struct MeetingCapture {
    stop: Arc<AtomicBool>,
    forwarder: Option<JoinHandle<()>>,
    /// The system-audio tap this meeting holds, when one opened. It is kept here
    /// so the stream outlives the forwarder and is released by the stop, never by
    /// the drop of a local.
    tap: TapOwner,
    /// Whether the meeting is hearing the other side of the call.
    hears_system_audio: bool,
}

impl MeetingCapture {
    /// Stops the microphone and waits for the forwarder to drain.
    ///
    /// Called before the session is closed, so the last sample captured reaches
    /// the recorder while it still has somewhere to put it. Dropping the capture
    /// afterwards is a no-op.
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(forwarder) = self.forwarder.take() {
            let _ = forwarder.join();
        }
        self.tap.stop();
    }

    /// Whether this meeting hears the other side of the call. A meeting whose tap
    /// was refused hears only the microphone, and its state says so.
    pub fn hears_system_audio(&self) -> bool {
        self.hears_system_audio
    }
}

impl Drop for MeetingCapture {
    fn drop(&mut self) {
        // A capture that is only dropped (an error path, a replaced stream) must
        // release the device too, or the next start finds it held.
        self.stop.store(true, Ordering::SeqCst);
        if let Some(forwarder) = self.forwarder.take() {
            let _ = forwarder.join();
        }
        self.tap.stop();
    }
}

/// Why a meeting's forwarder waits before looking at the tap again. A block is
/// 100 ms; this only bounds how long a tap block can sit behind a quiet
/// microphone, and it is a wait on a channel, not a sleep in a test.
const BLOCK_WAIT_MS: u64 = 40;

/// Opens the default input device, the system-audio tap, and the one timeline
/// they are mixed into, and sends `meeting:state` to `app` whenever the
/// sources change mid-meeting, so the panel redraws now instead of waiting
/// for its five-second poll.
///
/// `Err` when there is no microphone, the device will not provide f32 input, or
/// the stream cannot be opened — the same failures `voice::Recording::start`
/// reports in the same words, because a person reading them is looking at the
/// same device. A tap that will not open is *not* an error: the meeting records
/// the microphone and says which side it hears.
pub fn start_notifying(app: tauri::AppHandle) -> Result<MeetingCapture, String> {
    start_with_app(system_audio::start, Some(app))
}

/// [`start_notifying`] with the tap given as a seam and no app handle, so the
/// timeline and the refused-tap path are proven by `cargo test --lib` instead
/// of by a real meeting.
pub fn start_with(tap: TapFactory) -> Result<MeetingCapture, String> {
    start_with_app(tap, None)
}

/// Opens the default input device and the real system-audio tap without an app
/// handle to notify, for probes and tests that drive a meeting without a
/// running shell. The shell's own path is [`start_notifying`].
pub fn start() -> Result<MeetingCapture, String> {
    start_with(system_audio::start)
}

fn start_with_app(
    tap: TapFactory,
    app: Option<tauri::AppHandle>,
) -> Result<MeetingCapture, String> {
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or("no microphone found — check the input device")?;
    let supported = device
        .supported_input_configs()
        .map_err(|e| format!("microphone configs: {e}"))?
        .into_iter()
        .find(|config: &cpal::SupportedStreamConfigRange| {
            config.channels() >= 1 && config.sample_format() == cpal::SampleFormat::F32
        })
        .ok_or("microphone does not provide f32 input")?;
    let picked = supported.with_max_sample_rate().config();
    let channels = picked.channels;
    let config = cpal::StreamConfig {
        channels: 1,
        ..picked
    };

    let (tx, rx) = sync_channel::<Vec<f32>>(QUEUE_BLOCKS);
    let stopped = Arc::new(AtomicBool::new(false));

    // The callback owns the downmix and nothing else; the block it produces
    // leaves through the channel, which does not block the device thread for long
    // and never holds the recorder's lock. Resampling happens once, in the
    // timeline, for both sides: a second cursor here would resample the
    // microphone into a different phase from the call it is mixed with.
    let sink_tx = tx.clone();
    let sink_stopped = Arc::clone(&stopped);
    let input_rate = config.sample_rate;
    let stream = device
        .build_input_stream(
            config,
            move |data: &[f32], _info: &cpal::InputCallbackInfo| {
                if sink_stopped.load(Ordering::Relaxed) {
                    return;
                }
                let mono = crate::mixer::downmix(data, channels as usize);
                if mono.is_empty() {
                    return;
                }
                match sink_tx.try_send(mono) {
                    Ok(()) | Err(TrySendError::Full(_)) => {}
                    // The forwarder is gone: the meeting was stopped.
                    Err(TrySendError::Disconnected(_)) => {}
                }
            },
            |err| eprintln!("ruoxi: meeting microphone error: {err}"),
            None,
        )
        .map_err(|e| format!("open microphone: {e}"))?;
    stream
        .play()
        .map_err(|e| format!("start microphone: {e}"))?;

    // The other side of the call. A tap that will not open is not a failed
    // meeting: the microphone records and the state says which side is heard.
    let (timeline, tap, tap_rx, hears_system_audio) = open_inputs(input_rate, tap);

    let stopped_for_thread = Arc::clone(&stopped);
    let forwarder = std::thread::Builder::new()
        .name("meeting-audio".to_string())
        .spawn(move || forward(rx, tap_rx, timeline, &stopped_for_thread, stream, app))
        .map_err(|e| format!("meeting audio thread: {e}"))?;

    Ok(MeetingCapture {
        stop: Arc::clone(&stopped),
        forwarder: Some(forwarder),
        tap,
        hears_system_audio,
    })
}

/// The meeting's two sources, decided before any of them is forwarded: the
/// timeline it will fill, the tap it holds (if one opened), the channel the call
/// arrives on, and whether the other side is being heard at all.
///
/// Split out of [`start_with`] because it is the whole of "what does a meeting
/// hear when the tap is refused" — a question a test can ask without a
/// microphone and without Apple answering.
fn open_inputs(
    microphone_rate: u32,
    tap: TapFactory,
) -> (MeetingAudio, TapOwner, Receiver<Vec<f32>>, bool) {
    let shape = TapShape::meeting();
    let (tap_tx, tap_rx) = sync_channel::<Vec<f32>>(system_audio::QUEUE_BLOCKS);
    let opened = tap(shape, tap_tx);
    let timeline = match &opened {
        Ok(_) => MeetingAudio::new(microphone_rate, shape.sample_rate),
        Err(reason) => {
            eprintln!("ruoxi: meeting system audio: {reason}");
            MeetingAudio::microphone_only(microphone_rate)
        }
    };
    let hears_system_audio = timeline.hears_system_audio();
    (timeline, TapOwner::new(opened.ok()), tap_rx, hears_system_audio)
}

/// Which sides the state should say a meeting hears, from the two facts the
/// capture can prove: the tap opened, and the timeline is not currently waiting
/// on a call that has said nothing for long enough to mean it.
///
/// A tap that never opened is the microphone alone for the whole meeting. A tap
/// that opened and went quiet is the microphone alone until the call speaks
/// again, and then it is both sides again — the state follows the audio rather
/// than the moment the timeline gave up (review, PR #135 finding 1).
fn sources_for(hears_system_audio: bool, written_off: bool) -> MeetingSources {
    if written_off {
        MeetingSources::MicrophoneOnly
    } else {
        // The same decision `meeting_start` reports when the tap answers, so the
        // forwarder's seed is what the shell already holds and the first block
        // never has to correct it (review 11:52 UTC, finding 2).
        MeetingSources::from_hears_system_audio(hears_system_audio)
    }
}

/// Reports a source transition once: updates `reported`, sets the recorder's
/// sources, and hands the resulting state to `notify`. A steady state stays
/// quiet so the panel is not re-rendered on every block.
fn report_source_transition(
    reported: &mut MeetingSources,
    next: MeetingSources,
    mut notify: impl FnMut(&MeetingState),
) {
    if next == *reported {
        return;
    }
    *reported = next;
    match next {
        MeetingSources::MicrophoneOnly => eprintln!(
            "ruoxi: meeting call audio has said nothing — recording the microphone alone"
        ),
        MeetingSources::MicrophoneAndCallAudio => {
            eprintln!("ruoxi: meeting call audio is being heard again")
        }
    }
    meeting_recorder::set_sources(next);
    let state = meeting_recorder::state_of(&meeting_recorder::indicator());
    notify(&state);
}

/// Moves every mixed block to the recorder until the capture is stopped.
///
/// The microphone and the call arrive on two channels at two rates, and the
/// recorder reads one timeline, so this thread owns the [timeline] and hands it
/// both sides: the call first (it is what a drain is usually waiting on), then
/// the microphone, then whatever the timeline can mix. The stream lives here on
/// purpose: cpal's macOS stream is not `Send`, so it cannot travel in the
/// returned value, and dropping it on this thread stops it on the thread that
/// started it — the same shape `voice.rs` uses.
///
/// [timeline]: MeetingAudio
fn forward(
    microphone: Receiver<Vec<f32>>,
    call: Receiver<Vec<f32>>,
    mut timeline: MeetingAudio,
    stopped: &AtomicBool,
    stream: cpal::Stream,
    app: Option<tauri::AppHandle>,
) {
    // What the shell was last told, so a transition is reported once and a
    // steady state is not re-reported every block. The seed is the state
    // `meeting_start` already reported through `set_sources` once the tap
    // answered — it reports `from_hears_system_audio` before the panel is shown
    // — so a granted tap reads both sides from the first block instead of
    // waiting for a quiet-then-speak transition (review 11:52 UTC, finding 1).
    // A meeting that never gets a tap is `MicrophoneOnly` both here and there,
    // and `open_inputs` logged the refusal.
    let tap_heard = timeline.hears_system_audio();
    let mut reported = sources_for(tap_heard, false);
    while !stopped.load(Ordering::SeqCst) {
        // Everything the call has handed us since the last block. Its blocks are
        // already mono at the tap's rate.
        loop {
            match call.try_recv() {
                Ok(block) => {
                    for mixed in timeline.push_system_blocks(&block, 1) {
                        meeting_recorder::push_block(&mixed);
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
            }
        }
        match microphone.recv_timeout(std::time::Duration::from_millis(BLOCK_WAIT_MS)) {
            Ok(block) => {
                for mixed in timeline.push_microphone_blocks(&block) {
                    meeting_recorder::push_block(&mixed);
                }
            }
            // A quiet device did not stop the meeting: keep waiting.
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
        // The tap opened and the other side has said nothing for longer than the
        // state waits (a granted tap that delivers nothing, a call route this
        // Mac cannot hear), or it spoke again after such a spell. Either way the
        // state follows the audio instead of claiming a call it never heard.
        let sources = sources_for(tap_heard, timeline.call_has_gone_quiet());
        report_source_transition(&mut reported, sources, |state| {
            if let Some(app) = app.as_ref() {
                notify_state(app, state);
            }
        });
    }
    // Still holding the last blocks queued before the stop: the seconds a person
    // spoke just before pressing stop are the seconds they will look for. The
    // call is drained first so the microphone's tail is mixed with it rather
    // than left waiting for a side that will not deliver again.
    while let Ok(block) = call.try_recv() {
        for mixed in timeline.push_system_blocks(&block, 1) {
            meeting_recorder::push_block(&mixed);
        }
    }
    while let Ok(block) = microphone.try_recv() {
        for mixed in timeline.push_microphone_blocks(&block) {
            meeting_recorder::push_block(&mixed);
        }
    }
    // And whatever the timeline itself is still holding — up to two seconds it
    // was keeping back for a side that owed it audio. The recorder is closed by
    // the stop that joined this thread, so this is the last block it can take.
    for mixed in timeline.release_blocks() {
        meeting_recorder::push_block(&mixed);
    }
    drop(stream);
}

/// RFC-0017 R5: the gate a meeting start passes before it builds a recorder or
/// opens a device. `Err` carries the switch's own words, the same sentence the
/// tray and the meeting prompt already show.
fn meeting_gate(settings: &settings::Settings) -> std::result::Result<(), String> {
    crate::capture::admit(settings)
        .map(|_| ())
        .map_err(|refusal| refusal.words().to_string())
}

/// R8's start: records a meeting the person asked for, from this Mac's
/// microphone, until [`meeting_stop`] or the tray's stop ends it.
///
/// R5: the capture switch is read at the gesture, before `MeetingRecorder::start`
/// and before any microphone or system-audio tap is opened; a paused start is
/// refused in the switch's own words.
///
/// `title` is what the tray and the panel show and what the note is filed under;
/// absent or blank takes [`DEFAULT_TITLE`]. The store root is the one every other
/// capture command opens (`app_data_dir`), so the meeting lands beside the
/// captures and `MeetingSessionStore` finds it without being told where to look.
#[tauri::command]
pub fn meeting_start(
    app: tauri::AppHandle,
    title: Option<String>,
) -> std::result::Result<MeetingState, String> {
    meeting_start_with_rule(app, title, None)
}

/// The rule a recording carries: the rule the prompt matched when a person
/// answered **Record**, otherwise the rule of a meeting window that is already
/// on screen, and only when none matches, the manual default. A stop reads it
/// back off the indicator to answer the meeting it recorded, so neither a
/// prompt-started nor a tray- or panel-started meeting is asked about again.
pub fn recorded_rule(rule: Option<&str>, windows: &[crate::capture::WindowMeta]) -> String {
    if let Some(rule) = rule.map(str::trim).filter(|rule| !rule.is_empty()) {
        return rule.to_string();
    }
    windows
        .iter()
        .filter(|window| !window.title.trim().is_empty())
        .find_map(|window| crate::meeting::matching_rule(&window.app, &window.title, &[]))
        .unwrap_or_else(|| MANUAL_RULE.to_string())
}

/// [`meeting_start`] with the rule the offer matched, so a meeting recorded from
/// the prompt keeps the prompt's rule instead of the manual default.
pub fn meeting_start_with_rule(
    app: tauri::AppHandle,
    title: Option<String>,
    rule: Option<String>,
) -> std::result::Result<MeetingState, String> {
    if meeting_recorder::is_recording() {
        return Err("a meeting is already recording".to_string());
    }
    meeting_gate(&settings::load(&app))?;
    let root = store_root(&app)?;
    let started_ms = crate::capture_store::now_ms();
    let title = title
        .map(|title| title.trim().to_string())
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| DEFAULT_TITLE.to_string());

    // The model seam: one 16 kHz window in, what was said out. The handle is
    // cloned into the closure because the recorder outlives this command.
    let model = app.clone();
    let transcribe: Transcribe = Box::new(move |window: &[f32]| {
        match crate::voice::transcribe(&model, window) {
            Ok(text) => text,
            Err(e) => {
                // A window the model could not read is not a window of silence:
                // say so, and let the meeting keep recording.
                eprintln!("ruoxi: meeting transcription: {e}");
                String::new()
            }
        }
    });

    let rule = match rule.as_deref().map(str::trim).filter(|rule| !rule.is_empty()) {
        Some(rule) => rule.to_string(),
        None => recorded_rule(None, &crate::capture::windows().unwrap_or_default()),
    };
    let recorder = MeetingRecorder::start(
        &root,
        &rule,
        title.clone(),
        started_ms,
        transcribe,
    )?;
    meeting_recorder::install(recorder)?;
    remember_title(&title);

    // Installed only once the recorder is in place: a microphone that cannot be
    // opened leaves a recording nobody can feed, so the start is undone rather
    // than reported as running.
    match start_notifying(app.clone()) {
        Ok(capture) => {
            meeting_recorder::set_sources(MeetingSources::from_hears_system_audio(
                capture.hears_system_audio(),
            ));
            install_capture(capture);
            eprintln!("ruoxi: meeting started ({title}) under {}", root.display());
            // The recording is now visible: a call that runs behind an
            // unchanged desktop is the trust problem this PRD removes (R2).
            let indicator = meeting_recorder::indicator();
            crate::meeting_notice::show_indicator(&app, &indicator);
            let state = meeting_recorder::state_of(&indicator);
            notify_state(&app, &state);
            Ok(state)
        }
        Err(e) => {
            let _ = meeting_recorder::stop_active(crate::capture_store::now_ms());
            Err(format!("meeting microphone: {e}"))
        }
    }
}

/// Where the meetings of this Mac live: the capture store's root, resolved the
/// way `capture_store`'s own commands resolve it.
fn store_root(app: &tauri::AppHandle) -> std::result::Result<std::path::PathBuf, String> {
    use tauri::Manager;
    app.path()
        .app_data_dir()
        .map_err(|e| format!("app data dir unavailable: {e}"))
}

/// The one microphone a meeting holds, so a stop can release it before the
/// session closes and a second start cannot open a second device.
static CAPTURE: std::sync::Mutex<Option<MeetingCapture>> = std::sync::Mutex::new(None);

fn capture_slot() -> std::sync::MutexGuard<'static, Option<MeetingCapture>> {
    // A poisoned lock still owns a usable slot; recover instead of panic.
    CAPTURE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Hands the running microphone to the stop path. A capture left over from a
/// previous meeting is stopped rather than leaked.
pub fn install_capture(capture: MeetingCapture) {
    let mut slot = capture_slot();
    if let Some(previous) = slot.take() {
        previous.stop();
    }
    *slot = Some(capture);
}

/// Releases the microphone of a meeting that is ending: the device is stopped
/// and joined before the session closes, so the last block is still delivered.
pub fn stop_capture() {
    let capture = capture_slot().take();
    if let Some(capture) = capture {
        capture.stop();
    }
}

/// The one stop every control performs: the tray's **Stop Meeting**, the
/// pill's **Stop** and the panel's stop all end a meeting here, so no route can
/// keep a different transcript or file a different note.
///
/// The microphone goes first: a block delivered after the close would be refused
/// by the session, and the seconds before the press would be lost. Then the
/// session closes with everything already heard, and `file_note` receives that
/// closed record — the shell passes the vault, a test passes a temp folder — so
/// the note is written from the record the stop produced instead of from a
/// second read of the meeting.
///
/// The voice seam is an argument rather than a call so the pill's stop can be
/// driven without a running app; `meeting_stop` is the shell's only caller and
/// fills it in with [`file_note`].
///
/// This function takes no app handle so a test can drive it without a running
/// app; callers with an app handle use [`stop_meeting_notified`], which also
/// tells any open panel to redraw its recording band now instead of waiting for
/// its five-second poll.
pub fn stop_meeting(ended_ms: u64, file_note: impl FnOnce(&SessionRecord)) -> MeetingState {
    stop_capture();
    let closing = meeting_recorder::stop_active(ended_ms);
    let record = match closing {
        Some(Err(reason)) => {
            eprintln!("ruoxi: meeting stop failed: {reason}");
            None
        }
        Some(Ok(record)) => Some(record),
        None => None,
    };
    if let Some(record) = record.as_ref() {
        file_note(record);
    }
    meeting_recorder::state_of(&meeting_recorder::indicator())
}

/// [`stop_meeting`] with the app handle the shell always has: emits the one
/// `meeting:state` event every stop owes, so an app caller cannot forget it.
pub fn stop_meeting_notified(
    app: &tauri::AppHandle,
    ended_ms: u64,
    file_note: impl FnOnce(&SessionRecord),
) -> MeetingState {
    let state = stop_meeting(ended_ms, file_note);
    notify_state(app, &state);
    state
}

/// R8 — the dismiss shortcut's meeting half. While a meeting records, ⌥⇧D
/// stops it through [`stop_meeting`] (the same stop the tray, the pill and the
/// panel use: the partial transcript is kept, the session closes and the note
/// is filed) and answers `true` so the shortcut does not also dismiss the
/// panel. When nothing records it answers `false`, letting the shortcut fall
/// through to its RFC-0011 meaning.
///
/// `ended_ms` and `file_note` are arguments so a test can drive the real
/// recorder slot without a running app; the shell passes the clock and
/// [`file_note`].
pub fn dismiss_shortcut(
    ended_ms: u64,
    file_note: impl FnOnce(&SessionRecord),
) -> Option<MeetingState> {
    if !meeting_recorder::is_recording() {
        return None;
    }
    Some(stop_meeting(ended_ms, file_note))
}

/// [`dismiss_shortcut`] with the app handle the shell always has: emits the one
/// `meeting:state` event the stop owes, so an app caller cannot forget it.
pub fn dismiss_shortcut_notified(
    app: &tauri::AppHandle,
    ended_ms: u64,
    file_note: impl FnOnce(&SessionRecord),
) -> Option<MeetingState> {
    let state = dismiss_shortcut(ended_ms, file_note)?;
    notify_state(app, &state);
    Some(state)
}

/// Tells any open panel the shell's meeting state after a start or a stop, so
/// the panel's recording band redraws now instead of waiting for its five-second
/// poll. Every route that changes the state emits this one event.
fn notify_state(app: &tauri::AppHandle, state: &MeetingState) {
    if let Err(e) = app.emit("meeting:state", state) {
        eprintln!("ruoxi: meeting:state emit failed: {e}");
    }
}

/// R8's stop, plus the note the meeting owes: closes the running meeting, writes
/// its section into the vault when one is configured, and answers the idle state
/// the panel redraws from.
///
/// A note that cannot be written does not fail the stop. The meeting is over the
/// moment the session closes — audio and transcript are on disk — and a person
/// pressing stop is not waiting on the vault; the path or the error is said on
/// stderr so a note that did not land can be found and written again.
#[tauri::command]
pub fn meeting_stop(
    app: tauri::AppHandle,
    now_ms: Option<u64>,
) -> std::result::Result<MeetingState, String> {
    let ended_ms = now_ms.unwrap_or_else(crate::capture_store::now_ms);
    let state = stop_meeting_notified(&app, ended_ms, |record| file_note(&app, record));
    // The tray and the panel end a meeting here too, so the pill raised for it
    // is dismissed from this one place instead of from the pill's own stop only:
    // a stop that leaves an indicator behind names a meeting nobody is in (R6).
    crate::meeting_notice::settle(
        &app,
        &crate::meeting_notice::MeetingNotice::Idle,
        &state.indicator,
    );
    crate::tray::refresh_meeting_line(&app);
    Ok(state)
}

/// Writes a closed meeting's note, structured when the brain returns a digest
/// and the existing flat-transcript note when the brain is unavailable or slow
/// (RFC-0019 §6/§4.5). Every path keeps the append-only atomic vault write.
fn write_note_with_summary<F>(
    root: &std::path::Path,
    vault: &std::path::Path,
    title: &str,
    record: &SessionRecord,
    structured_summary: bool,
    summarize: F,
) -> std::result::Result<std::path::PathBuf, String>
where
    F: FnOnce(&serde_json::Value) -> std::result::Result<serde_json::Value, String>,
{
    if !structured_summary {
        return crate::meeting_note::write(root, vault, title, record);
    }
    let structured = (|| {
        let request = crate::meeting_note::summary_request(root, title, record)?;
        let digest = summarize(&request)?;
        let path = crate::meeting_note::write_structured(root, vault, title, record, &digest)?;
        let mode = digest
            .get("mode")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unknown");
        Ok::<_, String>((path, mode.to_string()))
    })();
    match structured {
        Ok((path, mode)) => {
            eprintln!("ruoxi: meeting note summarized ({mode})");
            Ok(path)
        }
        Err(reason) => {
            eprintln!("ruoxi: meeting note fallback: {reason}");
            crate::meeting_note::write(root, vault, title, record)
        }
    }
}

/// Writes the note a closed meeting owes, if this Mac has a vault.
///
/// Everything here is a report, never an error: the caller has already stopped
/// the meeting, and nothing it can say would make the meeting run again.
pub(crate) fn file_note(app: &tauri::AppHandle, record: &SessionRecord) {
    use tauri::Manager;
    let settings = settings::load(app);
    let structured_summary = settings.meeting_context_summary;
    let vault = match settings.vault_path {
        Some(vault) => vault,
        None => {
            eprintln!(
                "ruoxi: meeting note skipped: no vault configured (Settings → Meetings)"
            );
            return;
        }
    };
    let root = match store_root(app) {
        Ok(root) => root,
        Err(e) => {
            eprintln!("ruoxi: meeting note skipped: {e}");
            return;
        }
    };
    // The heading is the name the tray showed for this call, not the id on disk.
    let title = remembered_title();
    let brain = app.state::<crate::brain::BrainLink>();
    match write_note_with_summary(
        &root,
        &vault,
        &title,
        record,
        structured_summary,
        |request| brain.rpc("meeting.summarize", request.clone()),
    ) {
        Ok(path) => eprintln!("ruoxi: meeting note written to {}", path.display()),
        Err(e) => eprintln!("ruoxi: meeting note skipped: {e}"),
    }
}

/// The title of the meeting this Mac is recording, so the note a stop writes is
/// filed under the name the person saw.
static LAST_TITLE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn remember_title(title: &str) {
    *LAST_TITLE.lock().unwrap_or_else(|e| e.into_inner()) = Some(title.to_string());
}

fn remembered_title() -> String {
    LAST_TITLE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_else(|| DEFAULT_TITLE.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meeting_recorder::MeetingIndicator;

    /// A tap that opened and does nothing: the seam's stand-in for Apple's.
    struct SilentTap;

    impl system_audio::SystemAudioTap for SilentTap {
        fn stop(self: Box<Self>) {}
    }

    fn tone(len: usize, rate: u32) -> Vec<f32> {
        (0..len)
            .map(|i| {
                let phase = std::f32::consts::TAU * 440.0 * i as f32 / rate as f32;
                phase.sin() * 0.5
            })
            .collect()
    }

    #[test]
    fn the_state_follows_the_call_rather_than_the_moment_it_gave_up() {
        // Review, PR #135 finding 1: the write-off was sticky and reported once,
        // so a call that was quiet for its first two seconds — a recording
        // started before the other person joined — stayed `MicrophoneOnly` for
        // the rest of the meeting, though their voice was captured and mixed
        // from the moment they spoke.
        assert_eq!(
            sources_for(true, false),
            MeetingSources::MicrophoneAndCallAudio,
            "a tap that opened and is being heard is both sides"
        );
        assert_eq!(
            sources_for(true, true),
            MeetingSources::MicrophoneOnly,
            "a tap that opened and went quiet is the microphone alone"
        );
        assert_eq!(
            sources_for(false, false),
            MeetingSources::MicrophoneOnly,
            "a tap that never opened is the microphone alone"
        );
        assert_eq!(
            sources_for(false, true),
            MeetingSources::MicrophoneOnly,
            "and it cannot become a call by being quiet"
        );
    }

    #[test]
    fn a_paused_meeting_is_refused_before_the_microphone() {
        // RFC-0017 R5: a paused switch refuses the start itself, in the same
        // words the tray and the meeting prompt use, and the refusal happens
        // before the recorder is built or a device can be opened.
        let mut paused = crate::settings::Settings::default();
        paused.pause_captures = true;
        assert_eq!(
            meeting_gate(&paused),
            Err(crate::capture::PAUSED_WORDS.to_string()),
            "the refusal is the switch's own words"
        );
        assert_eq!(
            meeting_gate(&paused).unwrap_err(),
            crate::capture::CaptureRefusal::Paused.words(),
            "one spelling across the note, the tray and the meeting start"
        );

        let unpaused = crate::settings::Settings::default();
        assert!(
            meeting_gate(&unpaused).is_ok(),
            "an unpaused switch lets the meeting start proceed"
        );

        // The gate is called inside `meeting_start` before the recorder and the
        // microphone/tap are touched, so `?` returns before either is reached.
        let source = include_str!("meeting_capture.rs");
        let start_at = source
            .find("pub fn meeting_start(")
            .expect("meeting_start is in this file");
        let start = &source[start_at..];
        let gate = start
            .find("meeting_gate(&settings::load(&app))?")
            .expect("meeting_start reads the switch through the gate");
        let recorder = start
            .find("MeetingRecorder::start(")
            .expect("meeting_start builds the recorder");
        let microphone = start
            .find("match start()")
            .expect("meeting_start opens the microphone and tap");
        assert!(
            gate < recorder,
            "the switch is read before the recorder is installed"
        );
        assert!(
            gate < microphone,
            "the switch is read before the microphone or system-audio tap opens"
        );

        // Every route into a meeting goes through meeting_start: the tray's item
        // and the meeting prompt's Record answer.
        let tray = include_str!("tray.rs");
        assert!(
            tray.contains("meeting_capture::meeting_start("),
            "the tray's meeting item reaches the gated start"
        );
        let notice = include_str!("meeting_notice.rs");
        assert!(
            notice.contains("meeting_capture::meeting_start_with_rule("),
            "the meeting prompt's Record answer reaches the gated start"
        );
    }

    #[test]
    fn the_first_block_agrees_with_what_the_start_told_the_shell() {
        // Review 11:52 UTC, finding 2: `meeting_start` reports
        // `from_hears_system_audio(tap_heard)` through `set_sources` before the
        // panel is shown, and the forwarder seeds `reported` with
        // `sources_for(tap_heard, false)`. If those two disagree the first block
        // reports nothing and the panel keeps the recorder's start value —
        // `MicrophoneOnly` — while the call is plainly audible. They are one
        // decision, so they cannot disagree.
        for tap_heard in [false, true] {
            assert_eq!(
                sources_for(tap_heard, false),
                MeetingSources::from_hears_system_audio(tap_heard),
                "the seed is the state the start already reported"
            );
        }
    }

    #[test]
    fn a_source_transition_notifies_once_and_a_steady_state_is_quiet() {
        // The panel listens for `meeting:state`; a mid-meeting change from both
        // sides to the microphone alone (or back) must notify it at once instead
        // of waiting for the five-second poll. Drive the same notifier seam the
        // forwarder hands its app handle to, so the state the panel receives is
        // proven, not just the dedupe decision.
        let _turn = crate::meeting_recorder::exclusive_slot();
        let _ = crate::meeting_recorder::take_active();
        let dir = tempfile::tempdir().expect("tempdir");
        let recorder = MeetingRecorder::start(
            dir.path(),
            "Google Meet",
            "Meet with Andi",
            1_700_000_000_000,
            Box::new(|_| "hello".to_string()),
        )
        .expect("start");
        crate::meeting_recorder::install(recorder).expect("install");

        let mut reported = MeetingSources::MicrophoneAndCallAudio;
        let mut notified: Vec<String> = Vec::new();

        report_source_transition(
            &mut reported,
            MeetingSources::MicrophoneAndCallAudio,
            |state| notified.push(state.sources.clone()),
        );
        assert!(notified.is_empty(), "a steady state must not re-notify");

        report_source_transition(
            &mut reported,
            MeetingSources::MicrophoneOnly,
            |state| notified.push(state.sources.clone()),
        );
        assert_eq!(reported, MeetingSources::MicrophoneOnly);
        assert_eq!(
            notified,
            vec!["Microphone only — allow Screen Recording".to_string()],
            "one event carrying the state the panel draws"
        );
        assert_eq!(
            crate::meeting_recorder::indicator().sources,
            MeetingSources::MicrophoneOnly,
            "the recorder and the emitted state agree"
        );

        report_source_transition(
            &mut reported,
            MeetingSources::MicrophoneOnly,
            |state| notified.push(state.sources.clone()),
        );
        assert_eq!(notified.len(), 1, "a steady state stays silent");

        report_source_transition(
            &mut reported,
            MeetingSources::MicrophoneAndCallAudio,
            |state| notified.push(state.sources.clone()),
        );
        assert_eq!(
            notified,
            vec![
                "Microphone only — allow Screen Recording".to_string(),
                "Microphone + call audio".to_string(),
            ]
        );
        let _ = crate::meeting_recorder::take_active();
    }

    #[test]
    fn meeting_without_the_tap_records_the_microphone_and_says_so() {
        // R3: a refused tap is not a failed meeting. Screen Recording not
        // granted, no display, an older macOS — all the same here: the
        // microphone still records, and the state says which side it hears
        // instead of claiming both.
        let refused: TapFactory = |_shape, _sink| Err("Screen Recording is not granted".to_string());
        let (mut audio, tap, _call, hears_system_audio) = open_inputs(48_000, refused);
        assert!(!tap.holds(), "a refused tap holds nothing");
        assert!(!hears_system_audio);
        assert!(!audio.hears_system_audio());

        // The room still reaches the timeline the recorder reads.
        let mixed = audio.push_microphone(&tone(4_800, 48_000));
        assert_eq!(mixed.len(), 1_600, "the microphone must still be recorded");
        assert!(mixed.iter().any(|s| s.abs() > 0.0));

        // And the state says one side, in the words the panel shows.
        let one_side = MeetingIndicator {
            active: true,
            title: "Meet with Andi".to_string(),
            sources: MeetingSources::from_hears_system_audio(hears_system_audio),
            ..MeetingIndicator::idle()
        };
        let state = meeting_recorder::state_of(&one_side);
        assert_eq!(state.sources, "Microphone only — allow Screen Recording");
        assert!(
            state.label.contains("Meet with Andi"),
            "the label is unchanged by the sources, saw {:?}",
            state.label
        );

        // A tap that does open says both — the state is the capture's answer,
        // not a constant.
        let opened: TapFactory = |_shape, _sink| Ok(Box::new(SilentTap));
        let (audio, mut tap, _call, hears_system_audio) = open_inputs(48_000, opened);
        assert!(tap.holds(), "an opened tap is held by the meeting");
        assert!(audio.hears_system_audio());
        let both = MeetingIndicator {
            sources: MeetingSources::from_hears_system_audio(hears_system_audio),
            ..one_side
        };
        assert_eq!(
            meeting_recorder::state_of(&both).sources,
            "Microphone + call audio"
        );
    }

    #[test]
    fn a_manual_start_carries_the_matching_rule() {
        let meet = crate::capture::WindowMeta {
            pid: 1,
            app: "Google Chrome".to_string(),
            title: "Meet - abc-defg-hij - Google Chrome".to_string(),
            minimized: false,
            focused: true,
            x: 0,
            y: 0,
            w: 1280,
            h: 800,
            layer: 0,
        };
        // A meeting the person starts from the tray or the panel while its
        // window is open records under that window's rule, so the stop answers
        // the meeting instead of declining the unrelated manual label.
        assert_eq!(recorded_rule(None, std::slice::from_ref(&meet)), "Google Meet");
        assert_eq!(
            recorded_rule(None, &[]),
            MANUAL_RULE,
            "no meeting window means the manual rule is the honest answer"
        );
        assert_eq!(
            recorded_rule(Some(" Zoom "), std::slice::from_ref(&meet)),
            "Zoom",
            "an explicit rule still wins over the window scan"
        );
    }

    #[test]
    fn the_dismiss_shortcut_stops_a_running_meeting() {
        use std::cell::Cell;

        let _turn = crate::meeting_recorder::exclusive_slot();
        let _ = crate::meeting_recorder::take_active();

        // Nothing is recording: the shortcut is not consumed, so ⌥⇧D keeps its
        // RFC-0011 meaning of dismissing the panel.
        let stopped_anything = Cell::new(false);
        assert!(
            dismiss_shortcut(1_700_000_010_000, |_| stopped_anything.set(true)).is_none(),
            "an idle shell leaves ⌥⇧D to dismiss the panel"
        );
        assert!(!stopped_anything.get());

        let dir = tempfile::tempdir().expect("tempdir");
        let recorder = crate::meeting_recorder::MeetingRecorder::start(
            dir.path(),
            "Google Meet",
            "Meet with Andi",
            1_700_000_000_000,
            Box::new(|_| "hello".to_string()),
        )
        .expect("start");
        crate::meeting_recorder::install(recorder).expect("install");
        assert!(crate::meeting_recorder::is_recording());

        let filed = Cell::new(false);
        let stopped = dismiss_shortcut(1_700_000_010_000, |record| {
            assert_eq!(
                record.close_reason,
                Some(crate::meeting_session::CloseReason::UserStopped),
                "the shortcut stops the meeting as the user stopped it"
            );
            filed.set(true);
        })
        .expect("⌥⇧D must stop the meeting that is recording");
        assert!(
            !stopped.indicator.active && stopped.label == "Not recording",
            "the shortcut returns the idle state its stop produced"
        );
        assert!(
            filed.get(),
            "the stop files the note through the one stop path"
        );
        assert!(
            !crate::meeting_recorder::is_recording(),
            "the recorder is closed after the shortcut"
        );
        assert!(
            dismiss_shortcut(1_700_000_011_000, |_| {}).is_none(),
            "a second press falls through to dismissing the panel"
        );
    }

    #[test]
    fn meeting_stop_writes_structured_note() {
        // R5: the live stop path asks the brain for a grounded digest and writes
        // front matter plus Summary, Decisions and Action items, every line
        // cited, into the configured daily vault note.
        let _turn = crate::meeting_recorder::exclusive_slot();
        let _ = crate::meeting_recorder::take_active();

        let store = tempfile::tempdir().expect("store");
        let vault = tempfile::tempdir().expect("vault");
        let started_ms = 1_767_000_000_000u64;
        let title = "Meet with Andi";
        let transcribe: Transcribe = Box::new(|_: &[f32]| "we ship on friday".to_string());
        let mut recorder = MeetingRecorder::start(
            store.path(),
            MANUAL_RULE,
            title,
            started_ms,
            transcribe,
        )
        .expect("start");
        let id = recorder.id().to_string();
        recorder
            .push_audio(&tone(16_000 * 10, 16_000))
            .expect("ten seconds of audio");
        recorder.settle();
        crate::meeting_recorder::install(recorder).expect("install");

        let mut noted: Option<std::path::PathBuf> = None;
        stop_meeting(started_ms + 10_000, |record| {
            noted = Some(
                write_note_with_summary(
                    store.path(),
                    vault.path(),
                    title,
                    record,
                    true,
                    |request| {
                        let chunks = request["chunks"].as_array().expect("chunks");
                        assert!(!chunks.is_empty(), "the closed transcript is sent");
                        assert_eq!(chunks[0]["index"], 0);
                        Ok(serde_json::json!({
                            "summary": [
                                {"text": "The team ships on Friday.", "chunks": [0], "time": "00:00"}
                            ],
                            "decisions": [
                                {"text": "Ship the beta on Friday.", "chunks": [0], "time": "00:00"}
                            ],
                            "action_items": [
                                {
                                    "text": "Ship the build.",
                                    "owner": "Andi",
                                    "deadline": "Friday",
                                    "chunks": [0],
                                    "time": "00:00"
                                }
                            ],
                            "mode": "llm",
                            "language": "en"
                        }))
                    },
                )
                .expect("structured note written"),
            );
        });

        let path = noted.expect("the stop filed the note");
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some(
                crate::meeting_note::daily_note_name(&crate::meeting_note::day_of(started_ms))
                    .as_str()
            ),
            "the structured note lands in the configured daily vault note"
        );
        let note = std::fs::read_to_string(&path).expect("read the note");
        assert!(note.contains(&format!("meeting: {id}")), "{note}");
        assert!(note.contains("## Meet with Andi"), "{note}");
        for heading in ["## Summary", "## Decisions", "## Action items"] {
            assert!(note.contains(heading), "missing {heading}: {note}");
        }
        assert!(
            note.contains("- The team ships on Friday. [chunk 0 · 00:00]"),
            "summary keeps its real chunk citation: {note}"
        );
        assert!(
            note.contains(
                "- Ship the build. (owner: Andi; deadline: Friday) [chunk 0 · 00:00]"
            ),
            "action item keeps owner, deadline and citation: {note}"
        );
        assert!(!note.contains("_None noted._"), "{note}");
    }

    #[test]
    fn meeting_context_summary_off_writes_flat_note() {
        // R7: with `meeting_context_summary` off, stopping a meeting writes the
        // existing flat-transcript note unchanged and never asks the brain.
        let _turn = crate::meeting_recorder::exclusive_slot();
        let _ = crate::meeting_recorder::take_active();

        let store = tempfile::tempdir().expect("store");
        let vault = tempfile::tempdir().expect("vault");
        let expected_vault = tempfile::tempdir().expect("expected vault");
        let started_ms = 1_767_000_000_000u64;
        let title = "Meet with Andi";
        let transcribe: Transcribe = Box::new(|_: &[f32]| "we ship on friday".to_string());
        let mut recorder = MeetingRecorder::start(
            store.path(),
            MANUAL_RULE,
            title,
            started_ms,
            transcribe,
        )
        .expect("start");
        recorder
            .push_audio(&tone(16_000 * 10, 16_000))
            .expect("ten seconds of audio");
        recorder.settle();
        crate::meeting_recorder::install(recorder).expect("install");

        let default_settings = crate::settings::Settings::default();
        assert!(
            default_settings.meeting_context_summary,
            "structured meeting summaries are on by default"
        );
        let settings = crate::settings::Settings {
            meeting_context_summary: false,
            ..default_settings
        };

        let mut noted: Option<std::path::PathBuf> = None;
        stop_meeting(started_ms + 10_000, |record| {
            noted = Some(
                write_note_with_summary(
                    store.path(),
                    vault.path(),
                    title,
                    record,
                    settings.meeting_context_summary,
                    |_| -> Result<serde_json::Value, String> {
                        panic!("off must not ask the brain to summarize")
                    },
                )
                .expect("flat note written"),
            );
            crate::meeting_note::write(store.path(), expected_vault.path(), title, record)
                .expect("flat reference note written");
        });

        let path = noted.expect("the stop filed the note");
        let written = std::fs::read_to_string(&path).expect("read the note");
        let expected_path = crate::meeting_note::daily_note_name(
            &crate::meeting_note::day_of(started_ms),
        );
        let expected = std::fs::read_to_string(expected_vault.path().join(expected_path))
            .expect("read reference");
        assert_eq!(written, expected, "off writes the flat note unchanged");
        assert!(
            !written.contains("## Summary")
                && !written.contains("## Decisions")
                && !written.contains("## Action items"),
            "no structured sections when off: {written}"
        );
        assert!(
            written.contains("we ship on friday"),
            "flat transcript kept: {written}"
        );
    }

    #[test]
    fn stopping_a_meeting_releases_the_tap() {
        // R4: a tap is a live stream, and a display hosts one at a time. A
        // meeting that stops without releasing it makes the next meeting deaf.
        static HELD: AtomicBool = AtomicBool::new(false);

        struct HeldTap;

        impl system_audio::SystemAudioTap for HeldTap {
            fn stop(self: Box<Self>) {
                HELD.store(false, Ordering::SeqCst);
            }
        }

        let one_at_a_time: TapFactory = |_shape, _sink| {
            if HELD.swap(true, Ordering::SeqCst) {
                return Err("a stream is already held".to_string());
            }
            Ok(Box::new(HeldTap))
        };

        let (_, mut tap, _call, hears_system_audio) = open_inputs(48_000, one_at_a_time);
        assert!(hears_system_audio && tap.holds());

        // A second meeting while the first still holds the stream is refused —
        // the failure this requirement exists to prevent.
        let (second_audio, second_tap, _call, second_hears) = open_inputs(48_000, one_at_a_time);
        assert!(!second_tap.holds());
        assert!(!second_hears);
        assert!(!second_audio.hears_system_audio());

        // Releasing the first makes the next start hear the call again, and a
        // second stop has nothing left to release.
        tap.stop();
        assert!(!tap.holds());
        tap.stop();

        let (_, mut next, _call, next_hears) = open_inputs(48_000, one_at_a_time);
        assert!(next_hears && next.holds());

        // Dropping the owner is the same teardown: an error path that never
        // reaches `stop` must not leak the stream either.
        drop(next);
        assert!(
            !HELD.load(Ordering::SeqCst),
            "dropping the capture must release the stream"
        );

        let (_, mut again, _call, again_hears) = open_inputs(48_000, one_at_a_time);
        assert!(again_hears && again.holds(), "a released tap can be re-opened");
        again.stop();
        assert!(!HELD.load(Ordering::SeqCst));
    }
}
