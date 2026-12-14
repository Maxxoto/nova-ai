//! What the person has been looking at (R1 of `docs/prd/live-companion.md`):
//! a bounded ring buffer of the frontmost window's frames and titles, held in
//! memory and never written anywhere.
//!
//! What keeps it from becoming a recorder is the bound: the buffer holds at
//! most the configured window of frames, and a frame older than that is
//! dropped, oldest first. There is no path on disk in this module — saving a
//! frame is a separate, user-initiated act (R5).

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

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
        let app = app.trim();
        !app.is_empty()
            && self
                .off_list
                .iter()
                .any(|listed| listed.eq_ignore_ascii_case(app))
    }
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

/// One frame of live context: a PNG in memory and the time it was taken.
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
    /// switch, `pause_captures` and the off-list — without throwing away what
    /// the buffer already holds.
    pub fn retune(&mut self, settings: &Settings) {
        self.enabled = settings.live_context.enabled;
        self.paused = settings.pause_captures;
        self.off_list = settings.live_context.off_list.clone();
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

    /// How many frames fell out of the window since the buffer was created.
    pub fn dropped(&self) -> u64 {
        self.dropped
    }

    /// The span the entries cover, when there are any.
    pub fn span_ms(&self) -> Option<u64> {
        match (self.entries.front(), self.entries.back()) {
            (Some(oldest), Some(newest)) => Some(newest.at_ms() - oldest.at_ms()),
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

    /// Which door would refuse `window` right now, if any.
    pub fn refusal(&self, window: &LiveWindow) -> Option<LiveSkip> {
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
        if self.off_list.iter().any(|app| {
            let app = app.trim();
            !app.is_empty() && app.eq_ignore_ascii_case(window.app.trim())
        }) {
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

    /// Throws the buffer away — what stopping the watch does (R3, R6).
    pub fn clear(&mut self) {
        self.entries.clear();
    }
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
        assert_eq!(
            live.admit(&window("Terminal", "make test"), frame(12_000)),
            Err(LiveSkip::Off)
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
}
