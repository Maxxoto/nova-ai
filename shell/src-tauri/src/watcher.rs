//! Watching one nominated window instead of shooting it (R1-R4 of
//! `docs/prd/coach-the-game.md`): the frame budget, the focus backoff, the
//! record of what it threw away, and how an answer comes back.
//!
//! A `screencapture`-style one-shot is aimed by a person and costs a drag; a
//! watch is aimed once, by naming a window, and then ticks on its own. What
//! keeps that from becoming a screen recorder is the budget: the loop may tick
//! as often as it likes, but only a tick [`FrameBudget::allows`] admits reaches
//! the capture, and every tick it refused is counted with its reason.

use std::collections::{BTreeMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::capture::{CaptureError, WindowMeta};

/// One frame every two seconds: fast enough that "what just happened" covers a
/// game's last beat, slow enough that a watch is not a recorder.
pub const DEFAULT_FRAME_INTERVAL_MS: u64 = 2_000;

/// Below this a watch is a video stream wearing a capture's clothes.
pub const MIN_FRAME_INTERVAL_MS: u64 = 250;

/// Above this a frame is older than the moment it is asked about.
pub const MAX_FRAME_INTERVAL_MS: u64 = 30_000;

/// How many frames a watch keeps. At the default two-second budget that is the
/// last eight seconds of play — "what just happened" — and it is a count, not a
/// duration, so the memory a watch holds is bounded by the budget the person
/// chose instead of by how long they left it running.
pub const WATCH_BUFFER_FRAMES: usize = 4;

fn default_interval_ms() -> u64 {
    DEFAULT_FRAME_INTERVAL_MS
}

/// Where an answer goes while a window is being watched (R4 of
/// `docs/prd/coach-the-game.md`).
///
/// A person watching a game is not looking at Ruoxi's panel, so the answer has
/// to arrive without the panel: either painted over the window they are already
/// looking at, or said out loud with nothing drawn. Which one is theirs to
/// choose, and the choice is a setting — not something the render path decides
/// again for every answer, which would lose it at the next launch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnswerMode {
    /// The HUD in the overlay window above the watched window: the answer, and
    /// the guide it can open (R5).
    #[default]
    Hud,
    /// Nothing on screen: the answer is spoken and the game keeps the display.
    Voice,
}

impl AnswerMode {
    /// The word `settings.json` carries, so a log or a tray row reads the same
    /// name the file does.
    pub fn as_str(self) -> &'static str {
        match self {
            AnswerMode::Hud => "hud",
            AnswerMode::Voice => "voice",
        }
    }
}

/// What one answer becomes while a watch is running. The two modes are a value
/// rather than a boolean, so the path that paints the HUD and the path that
/// speaks cannot disagree about which one the person picked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Delivery {
    /// Drawn in the overlay above the watched window.
    Hud { text: String },
    /// Spoken only; nothing is painted over the game.
    Voice { text: String },
}

impl Delivery {
    /// The words being delivered, whichever way they are delivered.
    pub fn text(&self) -> &str {
        match self {
            Delivery::Hud { text } | Delivery::Voice { text } => text,
        }
    }

    pub fn shows_hud(&self) -> bool {
        matches!(self, Delivery::Hud { .. })
    }
}

impl AnswerMode {
    /// How this mode delivers `answer`. The text is trimmed once, here, so a
    /// HUD line and a spoken sentence carry the same words.
    pub fn delivery(self, answer: &str) -> Delivery {
        let text = answer.trim().to_string();
        match self {
            AnswerMode::Hud => Delivery::Hud { text },
            AnswerMode::Voice => Delivery::Voice { text },
        }
    }
}

/// The person's watch settings: the frame budget, and how the answer comes
/// back to them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchSettings {
    #[serde(default = "default_interval_ms")]
    pub interval_ms: u64,
    /// How an answer reaches the person (R4). Absent from an older
    /// `settings.json` reads as the HUD, which is what a watch without the key
    /// meant.
    #[serde(default)]
    pub answer: AnswerMode,
}

impl Default for WatchSettings {
    fn default() -> Self {
        Self {
            interval_ms: default_interval_ms(),
            answer: AnswerMode::default(),
        }
    }
}

impl WatchSettings {
    /// Clamps a hand-edited `settings.json` into the range a watch is honest
    /// in, the same way `Settings::normalize` bounds every other field.
    pub fn normalize(&mut self) {
        self.interval_ms = self
            .interval_ms
            .clamp(MIN_FRAME_INTERVAL_MS, MAX_FRAME_INTERVAL_MS);
    }

    pub fn frame_budget(&self) -> FrameBudget {
        FrameBudget::new(self.interval_ms)
    }

    /// How this watch's answers reach the person. Pure: the settings decide,
    /// so the render path and its test read the same value with no window on
    /// screen.
    pub fn delivery(&self, answer: &str) -> Delivery {
        self.answer.delivery(answer)
    }
}

/// The shortest gap between two frames, in milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameBudget {
    pub interval_ms: u64,
}

impl FrameBudget {
    pub fn new(interval_ms: u64) -> Self {
        Self {
            interval_ms: interval_ms.clamp(MIN_FRAME_INTERVAL_MS, MAX_FRAME_INTERVAL_MS),
        }
    }

    /// Whether a tick at `now_ms` may take a frame. The first tick always may,
    /// and a tick exactly `interval_ms` after the last frame is due, not early.
    pub fn allows(&self, last_capture_ms: Option<u64>, now_ms: u64) -> bool {
        match last_capture_ms {
            None => true,
            Some(last) => now_ms.saturating_sub(last) >= self.interval_ms,
        }
    }

    /// How many frames a window of `elapsed_ms` admits at most.
    pub fn frames_per(&self, elapsed_ms: u64) -> u64 {
        elapsed_ms / self.interval_ms
    }
}

/// The window the person nominated: one app's window, named by the same
/// enumeration the capture paths already use (`capture.rs` `WindowMeta`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchTarget {
    pub pid: u32,
    pub app: String,
    pub title: String,
}

impl WatchTarget {
    pub fn from_window(window: &WindowMeta) -> Self {
        Self {
            pid: window.pid,
            app: window.app.clone(),
            title: window.title.clone(),
        }
    }

    /// What a HUD or a tray row can say about the watch.
    pub fn label(&self) -> String {
        if self.title.trim().is_empty() {
            self.app.clone()
        } else {
            format!("{} — {}", self.app, self.title)
        }
    }
}

/// Why a tick did not take a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DropReason {
    Budget,
    /// The nominated window is not frontmost (unfocused or minimised), so the
    /// watcher backs off instead of capturing a window the person is not on.
    Inactive,
}

impl DropReason {
    pub fn as_str(self) -> &'static str {
        match self {
            DropReason::Budget => "budget",
            DropReason::Inactive => "inactive",
        }
    }
}

/// One captured frame, in memory. No path, no id: a watched frame is not a
/// capture record until something asks for it to be saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchedFrame {
    pub png: Vec<u8>,
    pub w_px: u32,
    pub h_px: u32,
    /// The tick this frame landed on, stamped by [`Watcher::step`].
    pub at_ms: u64,
}

/// What one tick of the watch loop did.
#[derive(Debug)]
pub enum Step {
    Captured(WatchedFrame),
    Dropped(DropReason),
    /// The capture declined the pixels; not a budget drop, so nothing is
    /// counted against the frame rate and the next tick tries again.
    Failed(CaptureError),
}

/// The record of a watch — the part a log can show, and the part that proves
/// drops were counted instead of skipped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WatchStats {
    pub captured: u64,
    pub failed: u64,
    /// Every refused tick, by the reason it was refused.
    pub dropped: BTreeMap<DropReason, u64>,
}

impl WatchStats {
    pub fn dropped(&self) -> u64 {
        self.dropped.values().sum()
    }

    pub fn dropped_for(&self, reason: DropReason) -> u64 {
        self.dropped.get(&reason).copied().unwrap_or(0)
    }
}

/// The last few seconds of a watch, in memory, oldest first. Bounded by frame
/// count: a push that overflows drops the oldest frame, and nothing here ever
/// writes a pixel anywhere — a watched frame is not a capture record, and the
/// store learns about it only when the person saves one (R6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchBuffer {
    capacity: usize,
    frames: VecDeque<WatchedFrame>,
}

impl Default for WatchBuffer {
    fn default() -> Self {
        Self::new(WATCH_BUFFER_FRAMES)
    }
}

impl WatchBuffer {
    /// A buffer of at most `capacity` frames; a zero capacity keeps nothing,
    /// which is a watch that can be read but never asked about.
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            frames: VecDeque::with_capacity(capacity),
        }
    }

    /// Adds the newest frame, dropping the oldest when the buffer is full. What
    /// falls out is not recorded: the buffer is the window a question is asked
    /// about, not a log of everything the watch ever saw.
    pub fn push(&mut self, frame: WatchedFrame) {
        if self.capacity == 0 {
            return;
        }
        if self.frames.len() == self.capacity {
            self.frames.pop_front();
        }
        self.frames.push_back(frame);
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    pub fn clear(&mut self) {
        self.frames.clear();
    }

    pub fn latest(&self) -> Option<&WatchedFrame> {
        self.frames.back()
    }

    /// The frames as an owned, oldest-first list — what crosses the wire on an
    /// ask, so the model reads the last few seconds in the order they happened.
    pub fn snapshot(&self) -> Vec<WatchedFrame> {
        self.frames.iter().cloned().collect()
    }

    /// How much play the buffer covers, from its oldest frame to its newest.
    pub fn span_ms(&self) -> u64 {
        match (self.frames.front(), self.frames.back()) {
            (Some(first), Some(last)) => last.at_ms.saturating_sub(first.at_ms),
            _ => 0,
        }
    }
}

/// One watch of one nominated window.
#[derive(Debug)]
pub struct Watcher {
    target: WatchTarget,
    budget: FrameBudget,
    /// How an answer about this watch reaches the person (R4), carried from
    /// the settings the watch was opened with so the mode cannot change under
    /// a running watch.
    answer: AnswerMode,
    last_capture_ms: Option<u64>,
    /// Whether the nominated window was last observed frontmost. A watcher
    /// starts active so a caller that has not observed a window yet (R1's
    /// budget-only path) still ticks; once observed, only focused and
    /// minimised=false resumes it.
    active: bool,
    stats: WatchStats,
    /// The last few seconds of this watch, in memory. R3 answers from it and R6
    /// drops it when the watch stops.
    buffer: WatchBuffer,
}

impl Watcher {
    pub fn new(target: WatchTarget, budget: FrameBudget) -> Self {
        Self {
            target,
            budget,
            answer: AnswerMode::default(),
            last_capture_ms: None,
            active: true,
            stats: WatchStats::default(),
            buffer: WatchBuffer::default(),
        }
    }

    /// A watch configured by the person's settings: the budget is theirs, the
    /// window is the one they nominated, and an answer comes back in the mode
    /// they chose.
    pub fn from_settings(target: WatchTarget, settings: &WatchSettings) -> Self {
        let mut watcher = Self::new(target, settings.frame_budget());
        watcher.answer = settings.answer;
        watcher
    }

    pub fn target(&self) -> &WatchTarget {
        &self.target
    }

    /// The mode an answer about this watch is delivered in (R4).
    pub fn answer_mode(&self) -> AnswerMode {
        self.answer
    }

    /// How this watch delivers `answer` — the HUD above its window, or voice
    /// only.
    pub fn delivery(&self, answer: &str) -> Delivery {
        self.answer.delivery(answer)
    }

    pub fn budget(&self) -> FrameBudget {
        self.budget
    }

    pub fn stats(&self) -> WatchStats {
        self.stats.clone()
    }

    /// The frames this watch is holding: what a hotkey ask answers from instead
    /// of capturing the screen again.
    pub fn buffer(&self) -> &WatchBuffer {
        &self.buffer
    }

    /// Drops every buffered frame without touching the target or the budget.
    /// R6's stop calls it; asking about a frame again afterwards is an ask with
    /// nothing to read.
    pub fn drop_frames(&mut self) {
        self.buffer.clear();
    }

    /// Record where the nominated window is now. A window that is unfocused or
    /// minimised is not frontmost: the watcher stops capturing on the next
    /// tick and only resumes when a later observation says it is frontmost
    /// again. `now_ms` keeps ticking while it idles, and every refused tick is
    /// counted as [`DropReason::Inactive`].
    pub fn observe(&mut self, window: &WindowMeta) {
        self.active = window.pid == self.target.pid && window.focused && !window.minimized;
    }

    /// The tick at `now_ms`: take a frame through `capture` when the budget
    /// admits one, otherwise record the refusal with its reason.
    ///
    /// `capture` is the caller's path to the pixels — the shell passes the
    /// window capture, the test passes a counter — so the budget is the only
    /// thing this module decides, and it is provable without a display.
    pub fn step<F>(&mut self, now_ms: u64, capture: F) -> Step
    where
        F: FnOnce(&WatchTarget) -> Result<WatchedFrame, CaptureError>,
    {
        if !self.active {
            *self.stats.dropped.entry(DropReason::Inactive).or_insert(0) += 1;
            return Step::Dropped(DropReason::Inactive);
        }

        if !self.budget.allows(self.last_capture_ms, now_ms) {
            *self.stats.dropped.entry(DropReason::Budget).or_insert(0) += 1;
            return Step::Dropped(DropReason::Budget);
        }

        match capture(&self.target) {
            Ok(mut frame) => {
                frame.at_ms = now_ms;
                self.last_capture_ms = Some(now_ms);
                self.stats.captured += 1;
                self.buffer.push(frame.clone());
                Step::Captured(frame)
            }
            Err(e) => {
                self.stats.failed += 1;
                Step::Failed(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn nominated() -> WatchTarget {
        WatchTarget {
            pid: 4321,
            app: "League of Legends".to_string(),
            title: "Game".to_string(),
        }
    }

    fn frame(w: u32, h: u32) -> WatchedFrame {
        WatchedFrame {
            png: vec![0x89, b'P', b'N', b'G'],
            w_px: w,
            h_px: h,
            at_ms: 0,
        }
    }

    #[test]
    fn watcher_idles_when_the_window_loses_focus() {
        let mut watcher = Watcher::new(nominated(), FrameBudget::new(DEFAULT_FRAME_INTERVAL_MS));
        let taken = Cell::new(0u32);
        let mut window = WindowMeta {
            pid: 4321,
            app: "League of Legends".to_string(),
            title: "Game".to_string(),
            minimized: false,
            focused: true,
            w: 1920,
            h: 1080,
        };
        let capture = |_target: &WatchTarget| {
            taken.set(taken.get() + 1);
            Ok(frame(1920, 1080))
        };

        watcher.observe(&window);
        assert!(matches!(watcher.step(0, capture), Step::Captured(_)));
        assert_eq!(taken.get(), 1);

        window.focused = false;
        watcher.observe(&window);
        for tick in 1..=3u64 {
            match watcher.step(tick * 2_000, capture) {
                Step::Dropped(DropReason::Inactive) => {}
                other => panic!("an unfocused window must idle, got {other:?}"),
            }
        }
        assert_eq!(
            taken.get(),
            1,
            "the capture closure must not run while the watched window is unfocused"
        );
        assert_eq!(watcher.stats().dropped_for(DropReason::Inactive), 3);
        assert_eq!(watcher.stats().dropped_for(DropReason::Budget), 0);

        window.focused = true;
        window.minimized = true;
        watcher.observe(&window);
        match watcher.step(8_000, capture) {
            Step::Dropped(DropReason::Inactive) => {}
            other => panic!("a minimised window must idle too, got {other:?}"),
        }
        assert_eq!(taken.get(), 1);
        assert_eq!(watcher.stats().dropped_for(DropReason::Inactive), 4);

        window.minimized = false;
        watcher.observe(&window);
        assert!(
            matches!(watcher.step(10_000, capture), Step::Captured(_)),
            "the watch resumes once the nominated window is frontmost again"
        );
        assert_eq!(taken.get(), 2);
        assert_eq!(watcher.stats().captured, 2);
    }

    #[test]
    fn watcher_respects_its_frame_budget() {
        let mut watcher = Watcher::new(nominated(), FrameBudget::new(DEFAULT_FRAME_INTERVAL_MS));
        let taken = Cell::new(0u32);
        let mut landed = Vec::new();
        for tick in 0..=40u64 {
            let now_ms = tick * 100;
            let step = watcher.step(now_ms, |_target| {
                taken.set(taken.get() + 1);
                Ok(frame(1920, 1080))
            });
            if let Step::Captured(f) = step {
                landed.push(f.at_ms);
            }
        }

        assert_eq!(
            landed,
            vec![0, 2_000, 4_000],
            "a two-second budget takes a frame at 0 s, 2 s and 4 s and nothing between"
        );
        assert_eq!(
            taken.get(),
            3,
            "the capture itself runs only on the ticks the budget admits"
        );
        assert_eq!(watcher.stats().captured, 3);
        assert_eq!(
            watcher.stats().dropped_for(DropReason::Budget),
            38,
            "the 38 ticks the budget refused are recorded with their reason"
        );
        assert_eq!(watcher.stats().dropped(), 38);
        assert_eq!(
            watcher.budget().interval_ms,
            DEFAULT_FRAME_INTERVAL_MS,
            "the watcher keeps the budget it was given — one frame per two seconds by default"
        );

        let defaults = WatchSettings::default();
        assert_eq!(defaults.interval_ms, DEFAULT_FRAME_INTERVAL_MS);
        assert_eq!(defaults.frame_budget().interval_ms, 2_000);
        let mut edited = WatchSettings {
            interval_ms: 10,
            ..Default::default()
        };
        edited.normalize();
        assert_eq!(edited.interval_ms, MIN_FRAME_INTERVAL_MS);

        let mut profile = crate::settings::Settings::default();
        assert_eq!(profile.watch.interval_ms, DEFAULT_FRAME_INTERVAL_MS);
        profile.watch.interval_ms = 10;
        profile.normalize();
        assert_eq!(profile.watch.interval_ms, MIN_FRAME_INTERVAL_MS);
    }
}
