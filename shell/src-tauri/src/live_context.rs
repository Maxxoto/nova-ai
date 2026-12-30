//! What the person has been looking at (R1 of `docs/prd/live-companion.md`):
//! a bounded ring buffer of the frontmost window's frames and titles, held in
//! memory and never written anywhere.
//!
//! What keeps it from becoming a recorder is the bound: the buffer holds at
//! most the configured window of frames, and a frame older than that is
//! dropped, oldest first. There is no path on disk in this module — saving a
//! frame is a separate, user-initiated act (R5).

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::capture::WindowMeta;
use crate::settings::Settings;

/// The default bound: the last minute of screen, at one frame every two
/// seconds — thirty frames plus the one on the boundary.
pub const DEFAULT_WINDOW_SECS: u64 = 60;

/// Below this the buffer answers "what was I reading" with the answer already
/// gone, and an ask costs more than the context it gets.
pub const MIN_WINDOW_SECS: u64 = 5;

/// Above this the buffer is a session recording in RAM, and every frame is
/// still paid for at vision prices when an ask attaches it.
pub const MAX_WINDOW_SECS: u64 = 600;

pub const DEFAULT_WINDOW_MS: u64 = DEFAULT_WINDOW_SECS * 1_000;

/// One frame every two seconds: fast enough that "what just happened" covers
/// the last beat, slow enough that a rolling window is not a recorder.
pub const DEFAULT_INTERVAL_MS: u64 = 2_000;

fn default_window_secs() -> u64 {
    DEFAULT_WINDOW_SECS
}

/// The person's live-context settings. Off until they turn it on: the whole
/// point of the feature is that context is kept only when it is asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveContextSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_window_secs")]
    pub window_secs: u64,
    /// R3: the apps whose windows never enter the buffer, whatever the switch
    /// says. A privacy list, not a watch list — the buffer takes any window the
    /// person is looking at except the ones they named here.
    #[serde(default)]
    pub off_list: Vec<String>,
}

impl Default for LiveContextSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            window_secs: default_window_secs(),
            off_list: Vec::new(),
        }
    }
}

impl LiveContextSettings {
    /// Clamps a hand-edited `settings.json` into the range a buffer is honest
    /// in, the same way `Settings::normalize` bounds every other field, and
    /// makes the off-list comparable: trimmed, empty entries dropped and each
    /// app named once, so `" 1Password "` and `"1password"` are one entry.
    pub fn normalize(&mut self) {
        self.window_secs = self.window_secs.clamp(MIN_WINDOW_SECS, MAX_WINDOW_SECS);
        let mut seen: Vec<String> = Vec::new();
        for app in self.off_list.drain(..) {
            let app = app.trim().to_string();
            if app.is_empty() || seen.iter().any(|kept| kept.eq_ignore_ascii_case(&app)) {
                continue;
            }
            seen.push(app);
        }
        self.off_list = seen;
    }

    pub fn window_ms(&self) -> u64 {
        self.window_secs * 1_000
    }

    /// Whether an app is on the person's off-list. Case-insensitive: the name
    /// comes from the window enumeration, which is whatever the app calls
    /// itself, and a list that missed a capital letter would be worse than none.
    pub fn is_off_listed(&self, app: &str) -> bool {
        off_list_matches(&self.off_list, app)
    }
}

/// The one off-list rule: trimmed, non-empty app names compared without case.
/// Both the settings helper and the buffer's refusal read it, so the two
/// cannot drift.
fn off_list_matches(off_list: &[String], app: &str) -> bool {
    let app = app.trim();
    !app.is_empty()
        && off_list
            .iter()
            .any(|listed| listed.trim().eq_ignore_ascii_case(app))
}

/// Why the buffer refused a frame (R3). Every refusal leaves what the buffer
/// already held exactly where it was: stopping is not forgetting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveSkip {
    /// `live_context.enabled` is false: the feature is opt-in.
    Off,
    /// `pause_captures` is on — the one switch that stops a hotkey capture
    /// stops this too, or it would be a watcher the pause does not pause.
    Paused,
    /// The frontmost app is on the person's off-list.
    OffList,
    /// The Mac is in Low Power Mode (R4): watching costs battery the person
    /// did not agree to spend.
    LowPower,
    /// The display is asleep (R4): there is no screen to watch until it wakes.
    DisplayAsleep,
}

impl LiveSkip {
    /// The word a tray row or a log line carries.
    pub fn as_str(self) -> &'static str {
        match self {
            LiveSkip::Off => "off",
            LiveSkip::Paused => "paused",
            LiveSkip::OffList => "off-list",
            LiveSkip::LowPower => "low power",
            LiveSkip::DisplayAsleep => "display asleep",
        }
    }
}

/// What the tray says about live context (R3): the state the buffer is in, in
/// words, built from the buffer alone so it can be proved without a menu bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveMark {
    /// Off in the person's settings.
    Off,
    /// On, but `pause_captures` holds it.
    Paused,
    /// On, but the Mac is in Low Power Mode (R4).
    LowPower,
    /// On, but the display is asleep (R4).
    DisplayAsleep,
    /// On and unpaused, with nothing held yet.
    Waiting,
    /// On, with `app`'s window held for the last `secs` seconds.
    Watch { app: String, secs: u64 },
}

impl LiveMark {
    /// `Terminal — last 40 s`, or the state in one word. The panel's context
    /// row and the tray row both read this.
    pub fn label(&self) -> String {
        match self {
            LiveMark::Off => "off".to_string(),
            LiveMark::Paused => "paused".to_string(),
            LiveMark::LowPower => "low power".to_string(),
            LiveMark::DisplayAsleep => "display asleep".to_string(),
            LiveMark::Waiting => "waiting for a frame".to_string(),
            LiveMark::Watch { app, secs } => format!("{app} — last {secs} s"),
        }
    }
}

/// The window a frame came from: the app, its title and the process id, read
/// from the frontmost candidate the shell already enumerates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveWindow {
    pub pid: u32,
    pub app: String,
    pub title: String,
}

impl LiveWindow {
    pub fn from_window(window: &WindowMeta) -> Self {
        Self {
            pid: window.pid,
            app: window.app.clone(),
            title: window.title.clone(),
        }
    }

    /// What a panel row or a tray mark can say about the source: `Terminal —
    /// make test`, or just the app when the window has no title.
    pub fn label(&self) -> String {
        if self.title.trim().is_empty() {
            self.app.clone()
        } else {
            format!("{} — {}", self.app, self.title)
        }
    }
}

/// One frame of live context: a PNG in memory and the wall-clock time it was
/// taken at, in milliseconds since the Unix epoch (`at_ms`), so the sidecar
/// can name the time as `HH:MM`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveFrame {
    pub png: Vec<u8>,
    pub w_px: u32,
    pub h_px: u32,
    pub at_ms: u64,
}

/// One frame of live context, with the window it came from: the title at that
/// moment is part of what an answer says it used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveEntry {
    pub window: LiveWindow,
    pub frame: LiveFrame,
}

impl LiveEntry {
    pub fn at_ms(&self) -> u64 {
        self.frame.at_ms
    }

    pub fn label(&self) -> String {
        self.window.label()
    }
}

/// The rolling window of recent frames. Bounded by both the configured span
/// and the frame count that span admits, so a burst of frames faster than the
/// budget cannot outgrow it and a gap cannot leave it unbounded.
#[derive(Debug)]
pub struct LiveContext {
    entries: VecDeque<LiveEntry>,
    window_ms: u64,
    interval_ms: u64,
    dropped: u64,
    /// R3: the three doors a frame has to pass — the switch, the pause and the
    /// off-list — kept on the buffer so the tray mark and the refusal are
    /// decided from the same state.
    enabled: bool,
    paused: bool,
    off_list: Vec<String>,
    /// R4: the machine's power state and the display's sleep state, both
    /// observed outside the buffer and fed in here. Either one stops the feed
    /// without touching what is already held.
    low_power: bool,
    display_asleep: bool,
}

impl LiveContext {
    pub fn new(window_ms: u64, interval_ms: u64) -> Self {
        Self {
            entries: VecDeque::new(),
            window_ms: window_ms.max(1),
            interval_ms: interval_ms.max(1),
            dropped: 0,
            enabled: false,
            paused: false,
            off_list: Vec::new(),
            low_power: false,
            display_asleep: false,
        }
    }

    /// The buffer the person's settings describe: their window, at the default
    /// one frame every two seconds, with the switch, pause and off-list the
    /// settings carry.
    pub fn from_settings(settings: &Settings) -> Self {
        let mut live = Self::new(settings.live_context.window_ms(), DEFAULT_INTERVAL_MS);
        live.retune(settings);
        live
    }

    /// Re-reads the parts of the settings a change can flip mid-session — the
    /// switch, `pause_captures` and the off-list. Pausing, a low-power Mac and
    /// a sleeping display keep what the buffer holds so waking can resume over
    /// it; turning the switch off is different, and throws every held frame
    /// away so no screen outlives the person's consent. An app newly added to
    /// the off-list loses its already-held frames immediately, while other
    /// apps' frames stay.
    pub fn retune(&mut self, settings: &Settings) {
        let was_enabled = self.enabled;
        self.enabled = settings.live_context.enabled;
        self.paused = settings.pause_captures;
        self.off_list = settings.live_context.off_list.clone();
        self.window_ms = settings.live_context.window_ms().max(1);
        if was_enabled && !self.enabled {
            self.clear();
        } else {
            // Saving an app to Never watch these apps is a privacy control
            // that must not wait for the buffer to age out: drop its held
            // frames now, before the window bound is applied.
            self.purge_off_listed();
            // A shorter window picked in Settings takes effect now, not at the
            // next launch: drop the frames that no longer fit, oldest first.
            self.evict_past_bounds();
        }
    }

    /// Drops every held frame whose app matches the current off-list, keeping
    /// the other apps' frames in order. The tray mark reads the remaining
    /// entries, so it is rebuilt from them without extra work. Purged frames
    /// are not counted in `dropped`, which is the rolling window ageing frames
    /// out, not a settings change removing them on purpose.
    fn purge_off_listed(&mut self) {
        let mut kept = VecDeque::with_capacity(self.entries.len());
        while let Some(entry) = self.entries.pop_front() {
            if !off_list_matches(&self.off_list, &entry.window.app) {
                kept.push_back(entry);
            }
        }
        self.entries = kept;
    }

    /// R4: records what the machine is doing. Being on low power or facing a
    /// sleeping display stops the feed; coming back to full power and a lit
    /// display resumes it over the entries that were already held.
    pub fn retune_power(&mut self, low_power: bool, display_asleep: bool) {
        self.low_power = low_power;
        self.display_asleep = display_asleep;
    }

    pub fn window_ms(&self) -> u64 {
        self.window_ms
    }

    pub fn interval_ms(&self) -> u64 {
        self.interval_ms
    }

    /// The most frames the configured window can hold, the boundary frame
    /// included.
    pub fn bound(&self) -> usize {
        (self.window_ms / self.interval_ms) as usize + 1
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entries(&self) -> &VecDeque<LiveEntry> {
        &self.entries
    }

    /// How many frames the rolling window aged out since the buffer was
    /// created; frames purged by an off-list change are not counted.
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// The span the entries cover, when there are any.
    pub fn span_ms(&self) -> Option<u64> {
        match (self.entries.front(), self.entries.back()) {
            (Some(oldest), Some(newest)) => Some(newest.at_ms().saturating_sub(oldest.at_ms())),
            _ => None,
        }
    }

    /// Adds one frame and returns whatever it pushed out, oldest first. The
    /// newest frame is always kept — a bound of zero would be a feature that
    /// answers from nothing — and the oldest goes first, which is what makes
    /// this a window of the recent past rather than a sample of it.
    pub fn record(&mut self, window: &LiveWindow, frame: LiveFrame) -> Vec<LiveEntry> {
        self.entries.push_back(LiveEntry {
            window: window.clone(),
            frame,
        });
        self.evict_past_bounds()
    }

    /// Drops the oldest frames until the newest fits the configured window and
    /// bound, keeping at least one. `record` calls it after every frame, and
    /// `retune` calls it when the person shrinks the window in Settings.
    fn evict_past_bounds(&mut self) -> Vec<LiveEntry> {
        let mut evicted = Vec::new();
        while self.entries.len() > 1 {
            let newest = self.entries.back().map(|e| e.at_ms()).unwrap_or(0);
            let oldest = self.entries.front().map(|e| e.at_ms()).unwrap_or(0);
            let past_span = newest.saturating_sub(oldest) > self.window_ms;
            let past_count = self.entries.len() > self.bound();
            if !past_span && !past_count {
                break;
            }
            if let Some(entry) = self.entries.pop_front() {
                evicted.push(entry);
                self.dropped += 1;
            }
        }
        evicted
    }

    /// The one door a frame comes in through while live context is running
    /// (R3). A frame is taken only when the feature is on, captures are not
    /// paused and the app is not on the off-list; every refusal says why and
    /// leaves the buffer as it was.
    pub fn admit(
        &mut self,
        window: &LiveWindow,
        frame: LiveFrame,
    ) -> Result<Vec<LiveEntry>, LiveSkip> {
        if let Some(skip) = self.refusal(window) {
            return Err(skip);
        }
        Ok(self.record(window, frame))
    }

    /// The doors that close the pump before any window is looked at: the
    /// switch, the pause and the two power states.
    pub fn closed(&self) -> Option<LiveSkip> {
        if !self.enabled {
            return Some(LiveSkip::Off);
        }
        if self.paused {
            return Some(LiveSkip::Paused);
        }
        if self.low_power {
            return Some(LiveSkip::LowPower);
        }
        if self.display_asleep {
            return Some(LiveSkip::DisplayAsleep);
        }
        None
    }

    /// Which door would refuse `window` right now, if any.
    pub fn refusal(&self, window: &LiveWindow) -> Option<LiveSkip> {
        if let Some(skip) = self.closed() {
            return Some(skip);
        }
        if off_list_matches(&self.off_list, &window.app) {
            return Some(LiveSkip::OffList);
        }
        None
    }

    /// What the tray shows: off, paused, waiting, or the app and the seconds it
    /// is held for. Built from the buffer alone so the mark cannot drift from
    /// what is actually held.
    pub fn mark(&self) -> LiveMark {
        if !self.enabled {
            return LiveMark::Off;
        }
        if self.paused {
            return LiveMark::Paused;
        }
        if self.low_power {
            return LiveMark::LowPower;
        }
        if self.display_asleep {
            return LiveMark::DisplayAsleep;
        }
        match self.entries.back() {
            None => LiveMark::Waiting,
            Some(newest) => LiveMark::Watch {
                app: newest.window.app.clone(),
                secs: self.span_ms().unwrap_or(0) / 1_000,
            },
        }
    }

    /// The newest frames an ask may carry: the buffer's own doors are checked
    /// first (off, paused, low power, display asleep), then the current
    /// off-list is applied to the held entries before selecting the newest
    /// [`ASK_FRAME_LIMIT`] frames. Reading the entries, the off-list and the
    /// doors under one lock keeps a settings change from racing the snapshot.
    fn ask_entries(&self) -> Option<Vec<LiveEntry>> {
        if self.closed().is_some() || self.is_empty() {
            return None;
        }
        let allowed: Vec<LiveEntry> = self
            .entries
            .iter()
            .filter(|entry| !off_list_matches(&self.off_list, &entry.window.app))
            .cloned()
            .collect();
        if allowed.is_empty() {
            return None;
        }
        let start = allowed.len().saturating_sub(ASK_FRAME_LIMIT);
        Some(allowed[start..].to_vec())
    }

    /// Throws every held frame away. Turning the live-context switch off is
    /// the only caller, through `retune`, so no held screen outlives the
    /// person's consent (R3, R5). Pausing, low power and a sleeping display
    /// keep the buffer so waking can resume over what it held.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// The newest frames an ask carries. The sidecar caps its own read at the same
/// number; sending the whole buffer over stdio would be a video.
pub const ASK_FRAME_LIMIT: usize = 5;

/// What one turn of the pump did.
#[derive(Debug, PartialEq, Eq)]
pub enum PumpOutcome {
    Held(LiveMark),
    Skipped(LiveSkip),
    NoWindow,
    CaptureFailed(String),
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// One turn of the pump: look at the frontmost window, ask the buffer whether
/// that window may be watched, capture one frame of it and admit it (R1–R4).
///
/// The window list is read before the screen grab and the refusal is asked
/// before either, so the switch off, a pause, a low-power Mac, a sleeping
/// display or an off-list app costs no screenshot at all. The window list and
/// the grab are arguments so a test drives deterministic frames without a
/// screen.
pub fn pump_once(
    live: &mut LiveContext,
    own_pid: u32,
    at_ms: u64,
    windows: impl FnOnce() -> Result<Vec<WindowMeta>, crate::capture::CaptureError>,
    capture: impl FnOnce() -> Result<crate::capture::Captured, crate::capture::CaptureError>,
) -> PumpOutcome {
    if let Some(skip) = live.closed() {
        return PumpOutcome::Skipped(skip);
    }
    let listed = match windows() {
        Ok(listed) => listed,
        Err(e) => return PumpOutcome::CaptureFailed(e.to_string()),
    };
    let Some(listed_window) = front_window(own_pid, &listed) else {
        return PumpOutcome::NoWindow;
    };
    if let Some(skip) = live.refusal(&listed_window) {
        return PumpOutcome::Skipped(skip);
    }
    let captured = match capture() {
        Ok(captured) => captured,
        Err(e) => return PumpOutcome::CaptureFailed(e.to_string()),
    };
    let (window, frame) = frame_from_capture(captured, listed_window, at_ms);
    match live.admit(&window, frame) {
        Ok(_) => PumpOutcome::Held(live.mark()),
        Err(skip) => PumpOutcome::Skipped(skip),
    }
}

fn front_window(own_pid: u32, listed: &[WindowMeta]) -> Option<LiveWindow> {
    let idx = crate::capture::frontmost_candidate(listed, own_pid)?;
    let front = &listed[idx];
    Some(LiveWindow {
        pid: front.pid,
        app: front.app.clone(),
        title: front.title.clone(),
    })
}

/// The captured window's own app and title are the truth if the frontmost
/// changed between the listing and the grab.
fn frame_from_capture(
    captured: crate::capture::Captured,
    listed_window: LiveWindow,
    at_ms: u64,
) -> (LiveWindow, LiveFrame) {
    let window = LiveWindow {
        pid: captured.target_pid.unwrap_or(listed_window.pid),
        app: captured.app.unwrap_or(listed_window.app),
        title: captured.title.unwrap_or(listed_window.title),
    };
    let frame = LiveFrame {
        png: captured.png,
        w_px: captured.w_px,
        h_px: captured.h_px,
        at_ms,
    };
    (window, frame)
}

static SHARED: OnceLock<Mutex<LiveContext>> = OnceLock::new();

fn shared_live() -> &'static Mutex<LiveContext> {
    SHARED.get_or_init(|| Mutex::new(LiveContext::new(DEFAULT_WINDOW_MS, DEFAULT_INTERVAL_MS)))
}

fn with_shared<T>(turn: impl FnOnce(&mut LiveContext) -> T) -> T {
    let mut live = shared_live().lock().unwrap_or_else(|e| e.into_inner());
    turn(&mut live)
}

/// Feeds the saved settings into the one buffer the app holds (R3).
pub fn sync_settings(settings: &Settings) {
    with_shared(|live| live.retune(settings));
}

/// What the one buffer the app holds is doing right now (R3, R4).
pub fn shared_mark() -> LiveMark {
    with_shared(|live| live.mark())
}

pub fn admit_shared(window: &LiveWindow, frame: LiveFrame) -> Result<Vec<LiveEntry>, LiveSkip> {
    with_shared(|live| live.admit(window, frame))
}

/// Empties the buffer the app holds.
pub fn clear_shared() {
    with_shared(|live| live.clear());
}

/// The newest frames of a buffer, in the shape `session.ask`'s `live_context`
/// field expects: `app`, `title`, `at_ms` and the PNG as base64.
pub fn ask_frames(entries: &[LiveEntry]) -> Vec<Value> {
    let start = entries.len().saturating_sub(ASK_FRAME_LIMIT);
    entries[start..]
        .iter()
        .map(|entry| {
            json!({
                "app": entry.window.app,
                "title": entry.window.title,
                "at_ms": entry.frame.at_ms,
                "image": crate::timeline::base64_encode(&entry.frame.png),
            })
        })
        .collect()
}

fn ask_names_no_capture(params: &Value) -> bool {
    params
        .get("capture_ids")
        .and_then(Value::as_array)
        .map(|ids| ids.is_empty())
        .unwrap_or(true)
}

/// The newest live frames an ask may carry right now, or `None` when the
/// buffer is off, paused, low-power, display-asleep, or holds nothing after
/// the current off-list is applied. The state check, the off-list filter and
/// the copy of the newest `ASK_FRAME_LIMIT` frames happen under one lock, so a
/// pump turn or a settings change cannot change the answer halfway (PR #140
/// review findings 1, 5, 8; RFC-0022 R3).
pub fn ask_snapshot(enabled: bool) -> Option<Vec<Value>> {
    if !enabled {
        return None;
    }
    let entries = with_shared(|live| live.ask_entries())?;
    Some(ask_frames(&entries))
}

/// Attaches a snapshot already taken by [`ask_snapshot`] to an ask payload
/// that names no capture (R2).
pub fn attach_frames(params: &mut Value, frames: Vec<Value>) -> bool {
    if !ask_names_no_capture(params) {
        return false;
    }
    params["live_context"] = Value::Array(frames);
    true
}

/// Adds the held live frames to an ask payload that names no capture (R2).
/// `enabled` is the person's switch, and [`ask_snapshot`] checks the buffer's
/// own doors (off, paused, low power, display asleep) under the same lock, so
/// a paused or off buffer never leaks into an ask. Returns whether it attached
/// any.
pub fn attach_to_ask(params: &mut Value, enabled: bool) -> bool {
    if !ask_names_no_capture(params) {
        return false;
    }
    match ask_snapshot(enabled) {
        Some(frames) => {
            params["live_context"] = Value::Array(frames);
            true
        }
        None => false,
    }
}

fn power_state() -> (bool, bool) {
    #[cfg(target_os = "macos")]
    let asleep = core_graphics::display::CGDisplay::main().is_asleep();
    // macOS is the shipped target; elsewhere the display-asleep door stays
    // open while off, pause and low power are still enforced.
    #[cfg(not(target_os = "macos"))]
    let asleep = false;
    (crate::stt_backend::low_power_mode(), asleep)
}

/// One pump turn against the shared buffer. The buffer lock is held only to
/// fold settings/power in, to check the off-list, and to admit: window
/// enumeration and the screen grab run outside it, so an ask or tray read
/// never waits on a grab (PR #140 review finding 4).
fn pump_shared_turn(
    settings: &Settings,
    low_power: bool,
    display_asleep: bool,
    own_pid: u32,
    at_ms: u64,
) -> LiveMark {
    let open = with_shared(|live| {
        live.retune(settings);
        live.retune_power(low_power, display_asleep);
        live.closed().is_none()
    });
    if open {
        if let Ok(listed) = crate::capture::windows() {
            if let Some(listed_window) = front_window(own_pid, &listed) {
                let allowed = with_shared(|live| live.refusal(&listed_window).is_none());
                if allowed {
                    if let Ok(admitted) = crate::capture::admit(settings) {
                        if let Ok(captured) =
                            crate::capture::capture_window(&admitted, own_pid)
                        {
                            let (window, frame) =
                                frame_from_capture(captured, listed_window, at_ms);
                            with_shared(|live| {
                                let _ = live.admit(&window, frame);
                            });
                        }
                    }
                }
            }
        }
    }
    shared_mark()
}

/// Starts the live-context pump for the life of the process (R1–R4): one turn
/// every `DEFAULT_INTERVAL_MS`, re-reading the person's settings and the
/// machine's power state each time so a switch moved in Settings or a closed
/// lid takes effect without a relaunch, and keeping the tray row truthful.
pub fn spawn(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        let own_pid = std::process::id();
        loop {
            let settings = crate::settings::load(&app);
            let (low_power, display_asleep) = power_state();
            let mark = pump_shared_turn(&settings, low_power, display_asleep, own_pid, now_ms());
            crate::tray::refresh_live_line(&app, &mark);
            std::thread::sleep(std::time::Duration::from_millis(DEFAULT_INTERVAL_MS));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(app: &str, title: &str) -> LiveWindow {
        LiveWindow {
            pid: 99,
            app: app.to_string(),
            title: title.to_string(),
        }
    }

    fn frame(at_ms: u64) -> LiveFrame {
        LiveFrame {
            png: vec![0x89, b'P', b'N', b'G'],
            w_px: 1920,
            h_px: 1080,
            at_ms,
        }
    }

    #[test]
    fn ring_buffer_drops_the_oldest_frame() {
        // What a fresh settings.json says: 60 s, one frame every 2 s.
        let mut live = LiveContext::new(DEFAULT_WINDOW_MS, DEFAULT_INTERVAL_MS);
        assert_eq!(
            live.bound(),
            31,
            "60 s at 2 s a frame is 30 frames plus the one on the boundary"
        );

        let mut widest = 0usize;
        for tick in 0..=45u64 {
            // 90 s of watching, one and a half windows of frames.
            live.record(&window("Terminal", "make test"), frame(tick * 2_000));
            widest = widest.max(live.len());
        }

        assert!(
            widest <= live.bound(),
            "the buffer never grew past its bound: {widest} > {}",
            live.bound()
        );
        let kept: Vec<u64> = live.entries().iter().map(|e| e.frame.at_ms).collect();
        assert_eq!(
            kept.first().copied(),
            Some(30_000),
            "the oldest frame still held is the one 60 s before the newest"
        );
        assert_eq!(kept.last().copied(), Some(90_000));
        assert_eq!(kept.len(), 31);
        assert_eq!(
            live.span_ms(),
            Some(60_000),
            "what is held covers the configured window and not a frame more"
        );
        assert_eq!(
            live.dropped(),
            15,
            "the 15 frames older than the window were dropped, oldest first"
        );
        assert_eq!(
            live.entries()[0].label(),
            "Terminal — make test",
            "each frame keeps the window it came from"
        );
    }

    #[test]
    fn moving_the_window_in_settings_bound_takes_effect_without_a_relaunch() {
        let mut settings = Settings::default();
        settings.live_context.enabled = true;
        let mut live = LiveContext::from_settings(&settings);
        for at_ms in [0u64, 20_000, 40_000, 60_000] {
            live.record(&window("Terminal", "make test"), frame(at_ms));
        }
        assert_eq!(live.len(), 4, "the default 60 s window holds all four frames");

        settings.live_context.window_secs = 15;
        live.retune(&settings);
        assert_eq!(live.window_ms(), 15_000);
        let kept: Vec<u64> = live.entries().iter().map(|e| e.frame.at_ms).collect();
        assert_eq!(
            kept,
            vec![60_000],
            "the shrunken window drops every frame older than 15 s, oldest first"
        );
        assert_eq!(live.dropped(), 3);
    }

    #[test]
    fn pump_skips_auxiliary_window_for_real_content_window() {
        // QA #296 / RFC-0028 R2: the pump shares the corrected picker, so an
        // untitled 32pt layer-0 auxiliary strip beside its app's real content
        // window is skipped and the held frame is the content window's.
        let mut settings = Settings::default();
        settings.live_context.enabled = true;
        let mut live = LiveContext::from_settings(&settings);

        let meta = |pid, app: &str, title: &str, focused, w, h| crate::capture::WindowMeta {
            pid,
            app: app.to_string(),
            title: title.to_string(),
            minimized: false,
            focused,
            x: 0,
            y: 0,
            w,
            h,
            layer: 0,
        };
        let listed = vec![
            meta(99, "Ruoxi", "Settings", true, 600, 400),
            meta(40, "Orca", "", false, 200, 32),
            meta(41, "Orca", "Document", false, 800, 600),
        ];
        let grabbed = crate::capture::Captured {
            scope: crate::capture_store::Scope::Window,
            png: crate::capture::encode_png(&[42u8; 4 * 4 * 4], 4, 4).expect("png"),
            w_px: 4,
            h_px: 4,
            scale: 1.0,
            app: Some("Orca".to_string()),
            title: Some("Document".to_string()),
            display_id: Some(1),
            origin_x: 0.0,
            origin_y: 0.0,
            selection: None,
            target_pid: Some(41),
        };

        let outcome = pump_once(&mut live, 99, 5_000, || Ok(listed), || Ok(grabbed));
        assert_eq!(
            outcome,
            PumpOutcome::Held(LiveMark::Watch {
                app: "Orca".to_string(),
                secs: 0
            }),
            "the pump holds the content window, not the auxiliary strip"
        );
        assert_eq!(live.len(), 1);
        assert_eq!(live.entries()[0].window.pid, 41);
        assert_eq!(live.entries()[0].window.app, "Orca");
        assert_eq!(live.entries()[0].window.title, "Document");
        assert_eq!(live.entries()[0].frame.at_ms, 5_000);

        // A list with only the auxiliary strip beside our own focused window
        // yields NoWindow: nothing is photographed or admitted.
        let mut bare = LiveContext::from_settings(&settings);
        let auxiliary_only = vec![
            meta(99, "Ruoxi", "Settings", true, 600, 400),
            meta(40, "Orca", "", false, 200, 32),
        ];
        let grabs = std::cell::Cell::new(0);
        let outcome = pump_once(
            &mut bare,
            99,
            9_000,
            || Ok(auxiliary_only),
            || {
                grabs.set(grabs.get() + 1);
                Err(crate::capture::CaptureError::NoTarget)
            },
        );
        assert_eq!(outcome, PumpOutcome::NoWindow);
        assert_eq!(grabs.get(), 0, "an auxiliary-only list is never photographed");
        assert!(bare.is_empty(), "nothing is admitted from the auxiliary strip");
    }

    #[test]
    fn live_context_respects_pause_and_the_off_list() {
        // What the person configured: the feature on, 1Password never watched.
        let mut settings = Settings::default();
        settings.live_context.enabled = true;
        settings.live_context.off_list =
            vec![" 1Password ".to_string(), String::new(), "1password".to_string()];
        settings.live_context.normalize();
        assert_eq!(
            settings.live_context.off_list,
            vec!["1Password".to_string()],
            "the off-list names each app once, trimmed"
        );
        assert!(settings.live_context.is_off_listed("1password"));
        assert!(!settings.live_context.is_off_listed("Terminal"));

        let mut live = LiveContext::from_settings(&settings);
        assert_eq!(
            live.mark(),
            LiveMark::Waiting,
            "on, and nothing held until the first frame lands"
        );

        // A frame from the app they are working in is taken.
        assert!(
            live.admit(&window("Terminal", "make test"), frame(0)).is_ok(),
            "an ordinary window is watched while live context is on"
        );
        assert_eq!(live.len(), 1);
        assert_eq!(
            live.mark(),
            LiveMark::Watch {
                app: "Terminal".to_string(),
                secs: 0
            },
            "the tray names the window it is holding"
        );

        // Pause captures: the switch that stops a hotkey capture stops this,
        // and it costs nothing already held.
        let mut paused = settings.clone();
        paused.pause_captures = true;
        live.retune(&paused);
        assert_eq!(live.mark(), LiveMark::Paused);
        assert_eq!(
            live.admit(&window("Terminal", "make test"), frame(2_000)),
            Err(LiveSkip::Paused),
            "a paused buffer takes nothing"
        );
        assert_eq!(
            live.len(),
            1,
            "pausing stops the feed without throwing away what it held"
        );
        assert_eq!(live.entries()[0].frame.at_ms, 0);

        // Un-pausing picks the feed back up where it left it.
        live.retune(&settings);
        assert!(live
            .admit(&window("Terminal", "make test"), frame(4_000))
            .is_ok());

        // The off-list is a hard door: the app never enters the buffer, and the
        // frames of the windows the person was actually using stay.
        for at_ms in [6_000u64, 8_000, 10_000] {
            assert_eq!(
                live.admit(&window("1Password", "Vault"), frame(at_ms)),
                Err(LiveSkip::OffList),
                "an off-list app is refused on every tick"
            );
        }
        assert!(
            live.entries().iter().all(|e| e.window.app != "1Password"),
            "nothing from the off-list app is in the buffer"
        );
        assert_eq!(
            live.mark(),
            LiveMark::Watch {
                app: "Terminal".to_string(),
                secs: 4
            },
            "the mark covers the seconds the buffer spans"
        );

        // Turning the feature off stops it as completely as pausing, and the
        // pause does not sit in the way of the switch.
        let mut off = settings.clone();
        off.live_context.enabled = false;
        live.retune(&off);
        assert_eq!(live.mark(), LiveMark::Off);
        assert!(
            live.is_empty(),
            "turning the feature off throws away what the buffer held"
        );
        assert_eq!(
            live.admit(&window("Terminal", "make test"), frame(12_000)),
            Err(LiveSkip::Off)
        );
    }

    #[test]
    fn off_list_change_purges_held_frames() {
        // QA #254: adding an app to Never watch these apps must drop the frames
        // already held from it, not wait for them to age out of the window.
        let mut settings = Settings::default();
        settings.live_context.enabled = true;
        let mut live = LiveContext::from_settings(&settings);

        // Both TextEdit and 1Password were watched before the person configured
        // the off-list, with 1Password the newest window in the buffer.
        live.admit(&window("TextEdit", "live-qa-note.txt"), frame(0))
            .expect("ordinary window admitted");
        live.admit(&window("TextEdit", "live-qa-note.txt"), frame(2_000))
            .expect("ordinary window admitted");
        live.admit(&window("1Password", "Vault"), frame(4_000))
            .expect("watched before it was off-listed");
        live.admit(&window("1Password", "Vault"), frame(6_000))
            .expect("watched before it was off-listed");
        assert_eq!(live.len(), 4);
        assert_eq!(
            live.mark(),
            LiveMark::Watch {
                app: "1Password".to_string(),
                secs: 6
            }
        );

        // Saving 1Password to the off-list (different case) purges its held
        // frames immediately and leaves the other app's frames intact.
        settings.live_context.off_list = vec!["1password".to_string()];
        live.retune(&settings);

        let kept: Vec<(&str, u64)> = live
            .entries()
            .iter()
            .map(|e| (e.window.app.as_str(), e.frame.at_ms))
            .collect();
        assert_eq!(kept, vec![("TextEdit", 0), ("TextEdit", 2_000)]);
        assert_eq!(
            live.mark(),
            LiveMark::Watch {
                app: "TextEdit".to_string(),
                secs: 2
            },
            "the mark is rebuilt from the entries that remain"
        );

        assert_eq!(
            live.dropped(),
            0,
            "a purge is not the rolling window ageing a frame out"
        );

        // The off-list still refuses new frames from the purged app.
        assert_eq!(
            live.admit(&window("1Password", "Vault"), frame(8_000)),
            Err(LiveSkip::OffList),
            "a purged app stays off the buffer"
        );
    }

    #[test]
    fn live_context_stops_under_low_power() {
        // R4 of `docs/prd/live-companion.md`: a machine on battery or a screen
        // nobody is looking at is not a place to keep watching from, and what
        // the buffer already held survives the pause.
        let mut settings = Settings::default();
        settings.live_context.enabled = true;
        let mut live = LiveContext::from_settings(&settings);
        assert!(live
            .admit(&window("Terminal", "make test"), frame(0))
            .is_ok());

        // Low power stops the feed and says why in words the tray can show.
        live.retune_power(true, false);
        assert_eq!(live.mark(), LiveMark::LowPower);
        assert_eq!(live.mark().label(), "low power");
        assert_eq!(
            live.admit(&window("Terminal", "make test"), frame(2_000)),
            Err(LiveSkip::LowPower),
            "a low-power Mac takes no frames"
        );
        assert_eq!(
            live.len(),
            1,
            "stopping under low power keeps what the buffer held"
        );

        // A sleeping display stops it too, even with power to spare.
        live.retune_power(false, true);
        assert_eq!(live.mark(), LiveMark::DisplayAsleep);
        assert_eq!(live.mark().label(), "display asleep");
        assert_eq!(
            live.admit(&window("Terminal", "make test"), frame(4_000)),
            Err(LiveSkip::DisplayAsleep),
            "a sleeping display has nothing to watch"
        );
        assert_eq!(live.len(), 1);
        assert_eq!(live.entries()[0].frame.at_ms, 0);

        // Waking resumes on top of the same entries, not a fresh buffer.
        live.retune_power(false, false);
        assert!(live
            .admit(&window("Terminal", "make test"), frame(6_000))
            .is_ok());
        assert_eq!(live.len(), 2);
        assert_eq!(
            live.entries().front().map(|e| e.frame.at_ms),
            Some(0),
            "the frame from before the pause is still held"
        );
        assert_eq!(
            live.mark(),
            LiveMark::Watch {
                app: "Terminal".to_string(),
                secs: 6
            }
        );
    }

    #[test]
    fn live_context_settings_clamp_the_window() {
        let mut settings = LiveContextSettings::default();
        assert_eq!(settings.window_secs, DEFAULT_WINDOW_SECS);
        assert!(
            !settings.enabled,
            "live context is opt-in: a fresh profile does not watch anything"
        );
        settings.window_secs = 1;
        settings.normalize();
        assert_eq!(settings.window_secs, MIN_WINDOW_SECS);
        settings.window_secs = 100_000;
        settings.normalize();
        assert_eq!(settings.window_secs, MAX_WINDOW_SECS);
    }
    #[test]
    fn the_pump_admits_the_frontmost_window_into_the_buffer() {
        // PR #140 review finding 1: `admit` had no production caller, so an
        // ask could never carry a frame. One pump turn looks at the frontmost
        // window, asks the buffer whether it may be watched, grabs one frame
        // and admits it.
        let mut settings = Settings::default();
        settings.live_context.enabled = true;
        let mut live = LiveContext::from_settings(&settings);

        let meta = |pid, app: &str, title: &str, focused| crate::capture::WindowMeta {
            pid,
            app: app.to_string(),
            title: title.to_string(),
            minimized: false,
            focused,
            x: 0,
            y: 0,
            w: 800,
            h: 600,
            layer: 0,
        };
        let listed = vec![
            meta(7, "Mail", "Inbox", false),
            meta(8, "Terminal", "make test", true),
        ];
        let grabbed = crate::capture::Captured {
            scope: crate::capture_store::Scope::Window,
            png: crate::capture::encode_png(&[10u8; 4 * 4 * 4], 4, 4).expect("png"),
            w_px: 4,
            h_px: 4,
            scale: 1.0,
            app: Some("Terminal".to_string()),
            title: Some("make test".to_string()),
            display_id: Some(1),
            origin_x: 0.0,
            origin_y: 0.0,
            selection: None,
            target_pid: Some(8),
        };

        let outcome = pump_once(&mut live, 99, 5_000, || Ok(listed), || Ok(grabbed));
        assert_eq!(
            outcome,
            PumpOutcome::Held(LiveMark::Watch {
                app: "Terminal".to_string(),
                secs: 0
            }),
            "the pump puts the frontmost window's frame in the buffer"
        );
        assert_eq!(live.len(), 1);
        assert_eq!(live.entries()[0].window.app, "Terminal");
        assert_eq!(live.entries()[0].window.title, "make test");
        assert_eq!(live.entries()[0].frame.at_ms, 5_000);

        // Off-list: the window is refused before the screen is grabbed at all,
        // so an app the person excluded is never even photographed.
        let mut guarded = Settings::default();
        guarded.live_context.enabled = true;
        guarded.live_context.off_list = vec!["1Password".to_string()];
        let mut live = LiveContext::from_settings(&guarded);
        let listed = vec![meta(9, "1Password", "Vault", true)];
        let grabs = std::cell::Cell::new(0);
        let outcome = pump_once(
            &mut live,
            99,
            7_000,
            || Ok(listed),
            || {
                grabs.set(grabs.get() + 1);
                Err(crate::capture::CaptureError::NoTarget)
            },
        );
        assert_eq!(outcome, PumpOutcome::Skipped(LiveSkip::OffList));
        assert_eq!(grabs.get(), 0, "an off-list app is not photographed");
        assert!(live.is_empty());

        // Off in settings: not even the window list is consulted.
        let mut off = LiveContext::from_settings(&Settings::default());
        let listed_calls = std::cell::Cell::new(0);
        let outcome = pump_once(
            &mut off,
            99,
            8_000,
            || {
                listed_calls.set(listed_calls.get() + 1);
                Ok(Vec::new())
            },
            || Err(crate::capture::CaptureError::NoTarget),
        );
        assert_eq!(outcome, PumpOutcome::Skipped(LiveSkip::Off));
        assert_eq!(listed_calls.get(), 0, "the switch off watches nothing");
    }

    #[test]
    fn the_ask_carries_the_newest_frames_with_their_windows() {
        // PR #140 review finding 1: the buffer's frames have to reach the
        // `session.ask` payload as the sidecar's `LiveFrame` shape.
        let mut settings = Settings::default();
        settings.live_context.enabled = true;
        let mut live = LiveContext::from_settings(&settings);
        for i in 0..7u64 {
            let window = LiveWindow {
                pid: 1,
                app: format!("App{i}"),
                title: "t".to_string(),
            };
            let frame = LiveFrame {
                png: vec![0x89, b'P', b'N', b'G', i as u8],
                w_px: 1,
                h_px: 1,
                at_ms: i * 2_000,
            };
            live.admit(&window, frame).expect("admitted");
        }
        let kept: Vec<LiveEntry> = live.entries().iter().cloned().collect();
        let frames = ask_frames(&kept);
        assert_eq!(
            frames.len(),
            ASK_FRAME_LIMIT,
            "only the newest few frames travel over stdio"
        );
        assert_eq!(frames[0]["app"], "App2");
        assert_eq!(frames[0]["title"], "t");
        assert_eq!(frames[0]["at_ms"], 4_000);
        assert_eq!(
            frames[0]["image"],
            crate::timeline::base64_encode(&[0x89, b'P', b'N', b'G', 2])
        );
        assert_eq!(frames.last().and_then(|f| f["at_ms"].as_u64()), Some(12_000));
    }

    #[test]
    fn ask_snapshot_drops_off_listed_frames() {
        // QA #254 / RFC-0022 R3: an ask must never attach held frames from an
        // app on the buffer's current off-list, even if a settings change
        // arrives between the buffer's retune and the ask. Other apps' frames
        // stay, and the off, pause, low-power and display-sleep doors still
        // close the snapshot as before.
        let _guard = crate::ask::WATCH_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        clear_shared();
        let mut settings = Settings::default();
        settings.live_context.enabled = true;
        sync_settings(&settings);

        admit_shared(&window("TextEdit", "live-qa-note.txt"), frame(0))
            .expect("TextEdit admitted");
        admit_shared(&window("1Password", "Vault"), frame(2_000))
            .expect("1Password held before off-list");
        admit_shared(&window("TextEdit", "live-qa-note.txt"), frame(4_000))
            .expect("TextEdit admitted");
        admit_shared(&window("1Password", "Vault"), frame(6_000))
            .expect("1Password held before off-list");

        // The buffer's current off-list now names 1Password (case-insensitive)
        // while its held frames are still present: the snapshot must filter
        // them out rather than trust that a purge already ran.
        with_shared(|live| live.off_list = vec!["1password".to_string()]);

        let frames = ask_snapshot(true).expect("kept frames remain");
        let apps: Vec<&str> = frames
            .iter()
            .map(|f| f["app"].as_str().unwrap_or(""))
            .collect();
        assert_eq!(apps, vec!["TextEdit", "TextEdit"]);
        assert_eq!(frames[0]["at_ms"], 0);
        assert_eq!(frames[1]["at_ms"], 4_000);

        // All held frames filtered out: the ask attaches nothing, not empty.
        with_shared(|live| {
            live.off_list = vec!["TextEdit".to_string(), "1Password".to_string()]
        });
        assert!(ask_snapshot(true).is_none());
        with_shared(|live| live.off_list = vec!["1password".to_string()]);

        // The existing doors still close the snapshot.
        let mut paused = settings.clone();
        paused.pause_captures = true;
        sync_settings(&paused);
        assert!(ask_snapshot(true).is_none(), "a paused buffer leaks nothing");
        sync_settings(&settings);
        assert!(ask_snapshot(false).is_none(), "the person's switch off wins");

        with_shared(|live| live.retune_power(true, false));
        assert!(ask_snapshot(true).is_none(), "low power closes the snapshot");
        with_shared(|live| live.retune_power(false, true));
        assert!(ask_snapshot(true).is_none(), "display asleep closes the snapshot");
        with_shared(|live| live.retune_power(false, false));
        assert!(ask_snapshot(true).is_some(), "restoring power resumes the snapshot");

        clear_shared();
        sync_settings(&Settings::default());
    }

}
