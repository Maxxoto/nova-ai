//! Watching one nominated window instead of shooting it (R1 of
//! `docs/prd/coach-the-game.md`): the frame budget and the record of what it
//! threw away, and the focus backoff that keeps it from watching a window
//! nobody is looking at (R2).
//!
//! A `screencapture`-style one-shot is aimed by a person and costs a drag; a
//! watch is aimed once, by naming a window, and then ticks on its own. What
//! keeps that from becoming a screen recorder is the budget: the loop may tick
//! as often as it likes, but only a tick [`FrameBudget::allows`] admits reaches
//! the capture, and every tick it refused is counted with its reason. What keeps
//! it from becoming a battery drain is [`Presence`]: a window that is not
//! frontmost is not captured at all, and [`Watcher::poll_delay_ms`] slows the
//! poll while it idles. Nothing here decides *when* to tick — the caller owns the
//! clock, and hands each tick the wall-clock milliseconds it happened at, which
//! is what makes the budget provable without a sleep.
//!
//! The frame itself is a PNG in memory and nothing else: this module knows no
//! store, so a watched frame cannot land on disk by accident. Writing one is
//! the user's choice, in a later requirement.

use std::collections::{BTreeMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::capture::{CaptureError, WindowMeta};
use crate::settings::Settings;

/// One frame every two seconds: fast enough that "what just happened" covers a
/// game's last beat, slow enough that a watch is not a recorder.
pub const DEFAULT_FRAME_INTERVAL_MS: u64 = 2_000;

/// Below this a watch is a video stream wearing a capture's clothes, and the
/// sidecar's vision budget (`capture_image.py`'s `MAX_EDGE_PX`) is paid for
/// every frame.
pub const MIN_FRAME_INTERVAL_MS: u64 = 250;

/// Above this a frame is older than the moment it is asked about, so the
/// buffer R3 answers from would be empty when the hotkey arrives.
pub const MAX_FRAME_INTERVAL_MS: u64 = 30_000;

/// How often the caller looks at a window that is not frontmost. Polling a
/// hidden window at the frame budget spends the budget on nothing: the window
/// cannot change while nothing renders to it, and the check is the only cost
/// left. Two seconds is still fast enough that a tab back into the game is
/// noticed before the user finishes the keystroke that asks about it.
pub const BACKOFF_POLL_MS: u64 = 2_000;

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
    /// in, the same way `Settings::normalize` bounds every other enum-ish field.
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

    /// Whether a tick at `now_ms` may take a frame. The first tick always may —
    /// a watch that opens on nothing has nothing to answer from — and a tick
    /// exactly `interval_ms` after the last frame is due, not early: the budget
    /// is a floor on the gap, not a strict inequality.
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

    /// What a HUD or a tray row can say about the watch: `League of Legends —
    /// Game`, or just the app when the window has no title.
    pub fn label(&self) -> String {
        if self.title.trim().is_empty() {
            self.app.clone()
        } else {
            format!("{} — {}", self.app, self.title)
        }
    }
}

/// Why a tick did not take a frame. A frame dropped because the window was
/// hidden says something different from one dropped because it was too soon, so
/// the two are counted apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DropReason {
    Budget,
    /// The nominated window was not frontmost, so there was nothing of it to
    /// capture. The cause is in [`Presence`]; the reason a tray row shows is
    /// that the watch is idling, not that it is keeping up.
    Backoff,
    /// The watch was stopped: its capture path is released, so a tick is not a
    /// frame the budget refused but a tick there is no watch left to run (R6).
    Stopped,
}

impl DropReason {
    pub fn as_str(self) -> &'static str {
        match self {
            DropReason::Budget => "budget",
            DropReason::Backoff => "backoff",
            DropReason::Stopped => "stopped",
        }
    }
}

/// What the tray says about a watch (R6): which window is being watched, how
/// many frames it holds, and whether the stop control has anything to stop.
/// Pure words, so the mark the tray draws and the test that reads it are one
/// value rather than two states to keep in step.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WatchMark {
    /// The window being watched; `None` is a watch that was stopped, which is
    /// the same state as one that was never started.
    pub target: Option<WatchTarget>,
    pub frames: usize,
    pub backing_off: bool,
}

impl WatchMark {
    pub fn watching(&self) -> bool {
        self.target.is_some()
    }

    /// Whether the stop control is live. A control that outlives the watch it
    /// stops is a click with nothing behind it, so the mark carries the answer
    /// instead of the tray guessing it from a second flag.
    pub fn can_stop(&self) -> bool {
        self.watching()
    }

    /// The mark in the words a menu row shows: the window by name, what the
    /// buffer holds, and — while the watch is idling on a window nobody is
    /// looking at — why it is not keeping up.
    pub fn label(&self) -> String {
        let Some(target) = self.target.as_ref() else {
            return "Not watching a window".to_string();
        };
        let frames = match self.frames {
            0 => "no frames yet".to_string(),
            1 => "1 frame".to_string(),
            n => format!("{n} frames"),
        };
        if self.backing_off {
            format!("Watching {} · {frames} · backing off", target.label())
        } else {
            format!("Watching {} · {frames}", target.label())
        }
    }
}

/// What a stop gave up, in the open: the window that was released, how many
/// frames were dropped, and the watch's own record of what it saw. The frames
/// themselves are not in here — a stop hands back a count, never pixels, so
/// nothing downstream can quietly save a watch the person stopped (R6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stopped {
    pub target: WatchTarget,
    pub frames_dropped: usize,
    pub stats: WatchStats,
}

/// What the nominated window looked like at one tick. The caller observes this
/// (the same `WindowMeta` enumeration every capture path uses) because a
/// watcher that guessed would capture whatever happened to be in front and
/// answer questions about the wrong window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Presence {
    #[default]
    Frontmost,
    /// Visible, but another app has the focus.
    Background,
    Minimised,
    /// The window no longer exists, or the system stopped reporting it.
    Gone,
}

impl Presence {
    pub fn from_window(window: &WindowMeta) -> Self {
        if window.minimized {
            Presence::Minimised
        } else if window.focused {
            Presence::Frontmost
        } else {
            Presence::Background
        }
    }

    /// Only a frontmost window is worth a frame. A background window may still
    /// render (a timer, a stream), but its frames are not what the person is
    /// asking about, and a minimised or gone one renders nothing at all.
    pub fn admits_frames(self) -> bool {
        matches!(self, Presence::Frontmost)
    }
}

/// One captured frame, in memory. No path, no id: a watched frame is not a
/// capture record until something asks for it to be saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WatchedFrame {
    pub png: Vec<u8>,
    pub w_px: u32,
    pub h_px: u32,
    /// The tick this frame landed on, stamped by [`Watcher::step`] so the
    /// buffer's age is the loop's clock and not the capture's.
    pub at_ms: u64,
}

/// What one tick of the watch loop did.
#[derive(Debug)]
pub enum Step {
    Captured(WatchedFrame),
    Dropped(DropReason),
    /// The window was gone, or the system refused the pixels. Not a drop: the
    /// budget was there and the capture declined, so nothing is counted against
    /// the frame rate and the next tick tries again.
    Failed(CaptureError),
}

/// The record of a watch — the part a tray row or a log can show, and the part
/// that proves drops were counted instead of skipped.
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
    /// Whether this watch still has a stream to read. [`Watcher::stop`] clears
    /// it and drops the buffer; a stopped watch refuses every tick instead of
    /// capturing again (R6).
    watching: bool,
    last_capture_ms: Option<u64>,
    /// The presence last observed, so the poll delay the caller reads reflects
    /// the window as it is now rather than as it was when the watch opened.
    presence: Presence,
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
            watching: true,
            last_capture_ms: None,
            presence: Presence::Frontmost,
            stats: WatchStats::default(),
            buffer: WatchBuffer::default(),
        }
    }

    /// A watch configured by the person's settings: the budget is theirs, the
    /// window is the one they nominated, and an answer comes back in the mode
    /// they chose.
    pub fn from_settings(target: WatchTarget, settings: &Settings) -> Self {
        let mut watcher = Self::new(target, settings.watch.frame_budget());
        watcher.answer = settings.watch.answer;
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

    pub fn is_watching(&self) -> bool {
        self.watching
    }

    /// The mark the tray draws for this watch: the window, what the buffer
    /// holds, and whether the stop control is live.
    pub fn mark(&self) -> WatchMark {
        WatchMark {
            target: if self.watching {
                Some(self.target.clone())
            } else {
                None
            },
            frames: self.buffer.len(),
            backing_off: self.is_backing_off(),
        }
    }

    /// Stops the watch: the stream is released and every buffered frame is
    /// dropped, so a stopped watch holds no pixel that could still be saved by
    /// accident. What it saw travels out as a count and the stats — never as
    /// frames, because this module has no store and R6 keeps a stop from
    /// becoming a write (the only save is one the person asks for).
    pub fn stop(&mut self) -> Stopped {
        self.watching = false;
        let frames_dropped = self.buffer.len();
        self.drop_frames();
        Stopped {
            target: self.target.clone(),
            frames_dropped,
            stats: self.stats.clone(),
        }
    }

    /// Whether the watch is currently idling because its window is not
    /// frontmost — what a tray row shows instead of a frame count.
    pub fn is_backing_off(&self) -> bool {
        !self.presence.admits_frames()
    }

    /// How long the caller may wait before the next tick. The frame budget while
    /// the window is frontmost; at least [`BACKOFF_POLL_MS`] while it is not.
    pub fn poll_delay_ms(&self) -> u64 {
        if self.is_backing_off() {
            self.budget.interval_ms.max(BACKOFF_POLL_MS)
        } else {
            self.budget.interval_ms
        }
    }

    /// The tick at `now_ms`: take a frame through `capture` when the window is
    /// frontmost and the budget admits one, otherwise record the refusal with
    /// its reason.
    ///
    /// `presence` is what the caller observed about the nominated window and
    /// `capture` is the caller's path to the pixels — the shell passes the
    /// window capture, the test passes a counter — so presence and budget are
    /// the only things this module decides, and both are provable without a
    /// display.
    pub fn step<F>(&mut self, now_ms: u64, presence: Presence, capture: F) -> Step
    where
        F: FnOnce(&WatchTarget) -> Result<WatchedFrame, CaptureError>,
    {
        // A stopped watch has no stream: the capture path is not reached at
        // all, so nothing can land in a buffer that was dropped (R6).
        if !self.watching {
            return Step::Dropped(DropReason::Stopped);
        }
        self.presence = presence;
        if self.is_backing_off() {
            *self.stats.dropped.entry(DropReason::Backoff).or_insert(0) += 1;
            return Step::Dropped(DropReason::Backoff);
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

    /// The watch loop ticks far more often than the budget allows — ten times a
    /// second, which is what a poll over a nominated window costs — and only the
    /// ticks the budget admits reach the capture. What the budget refused is
    /// counted, not silently skipped.
    #[test]
    fn watcher_respects_its_frame_budget() {
        let mut watcher = Watcher::new(nominated(), FrameBudget::new(DEFAULT_FRAME_INTERVAL_MS));
        let taken = Cell::new(0u32);
        let mut landed = Vec::new();
        for tick in 0..=40u64 {
            let now_ms = tick * 100;
            let step = watcher.step(now_ms, Presence::Frontmost, |_target| {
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
            "the capture itself runs only on the ticks the budget admits, never inside the window"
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
    }

    /// A nominated window that is not frontmost costs nothing: the watch stops
    /// capturing, records every refused tick as backoff, and reports a slower
    /// poll so the caller backs off with it. It resumes the moment the window is
    /// frontmost again — the buffer is not filled with frames of whatever
    /// happened to be in front instead.
    #[test]
    fn watcher_idles_when_the_window_loses_focus() {
        let mut watcher = Watcher::new(nominated(), FrameBudget::new(DEFAULT_FRAME_INTERVAL_MS));
        assert_eq!(
            watcher.poll_delay_ms(),
            DEFAULT_FRAME_INTERVAL_MS,
            "a fresh watch polls at its frame budget, not slower"
        );

        let taken = Cell::new(0u32);
        let captures = Cell::new(0u32);
        let observe = |watcher: &mut Watcher, presence: Presence, tick: u64| {
            let step = watcher.step(tick * 100, presence, |_target| {
                taken.set(taken.get() + 1);
                Ok(frame(1920, 1080))
            });
            if matches!(step, Step::Captured(_)) {
                captures.set(captures.get() + 1);
            }
            step
        };

        // Two seconds frontmost: a frame on the first tick and one at 2 s.
        for t in 0..=20u64 {
            observe(&mut watcher, Presence::Frontmost, t);
        }
        assert_eq!(captures.get(), 2, "a frontmost window is watched on its budget");

        // Ten seconds in the background: not one frame, and every one of the
        // hundred ticks is recorded as backoff rather than silently skipped.
        let before = watcher.stats().dropped_for(DropReason::Backoff);
        for t in 21..=120u64 {
            observe(&mut watcher, Presence::Background, t);
        }
        assert_eq!(
            captures.get(),
            2,
            "a window that lost focus is not captured — not even once over ten seconds"
        );
        assert_eq!(
            watcher.stats().dropped_for(DropReason::Backoff) - before,
            100,
            "every backing-off tick is recorded with its reason"
        );
        assert!(
            watcher.poll_delay_ms() >= BACKOFF_POLL_MS,
            "backing off slows the poll instead of spinning on a hidden window"
        );

        // Minimised is the same fact with a different cause, and is not a
        // capture either.
        for t in 121..=220u64 {
            observe(&mut watcher, Presence::Minimised, t);
        }
        assert_eq!(captures.get(), 2, "a minimised window is not captured");

        // Frontmost again: the watch resumes on the first tick, at its budget
        // poll, without waiting out an interval it slept through.
        let step = observe(&mut watcher, Presence::Frontmost, 221);
        assert!(
            matches!(step, Step::Captured(_)),
            "the watch resumes as soon as its window is frontmost again"
        );
        assert_eq!(captures.get(), 3);
        assert_eq!(
            watcher.poll_delay_ms(),
            DEFAULT_FRAME_INTERVAL_MS,
            "resuming restores the frame budget's poll"
        );
        assert_eq!(watcher.stats().captured, 3);
        assert_eq!(
            taken.get(),
            3,
            "the capture never runs for a tick the window was not frontmost on"
        );
    }

    /// R6: stopping a watch releases the stream and drops what it held. The
    /// tray's mark loses its window and its stop control goes dead in the same
    /// moment, and a tick afterwards never reaches the capture path — so a
    /// stopped watch cannot put a pixel back in a buffer it no longer has. The
    /// frames are dropped, not stored: the report is a count, not a picture,
    /// and this module has no store to write one to.
    #[test]
    fn stopping_the_watch_drops_the_buffer() {
        let mut watcher = Watcher::new(nominated(), FrameBudget::new(DEFAULT_FRAME_INTERVAL_MS));
        for tick in 0..=2u64 {
            watcher.step(tick * 2_000, Presence::Frontmost, |_target| {
                Ok(frame(1920, 1080))
            });
        }
        assert_eq!(
            watcher.buffer().len(),
            3,
            "the watch holds the frames it took"
        );
        assert!(
            watcher.mark().can_stop(),
            "a running watch offers its stop control"
        );
        assert!(
            watcher.mark().label().contains("League of Legends"),
            "the tray mark names the window being watched"
        );

        let stopped = watcher.stop();
        assert_eq!(
            stopped.frames_dropped, 3,
            "the stop reports how many frames it dropped"
        );
        assert_eq!(stopped.target, nominated());
        assert!(
            watcher.buffer().is_empty(),
            "the buffer is dropped, not paused"
        );
        assert!(!watcher.is_watching());
        let mark = watcher.mark();
        assert!(
            !mark.can_stop(),
            "a stopped watch has no control left to press twice"
        );
        assert_eq!(mark.label(), "Not watching a window");

        // Released, not idle: the next tick never reaches the capture path.
        let taken = Cell::new(0u32);
        let step = watcher.step(4_000, Presence::Frontmost, |_target| {
            taken.set(taken.get() + 1);
            Ok(frame(1920, 1080))
        });
        assert!(matches!(step, Step::Dropped(DropReason::Stopped)));
        assert_eq!(
            taken.get(),
            0,
            "the capture path is released, not merely skipped"
        );
        assert!(
            watcher.buffer().is_empty(),
            "nothing a stopped watch does puts a frame back in the buffer"
        );
    }

    /// The mark is the tray's whole state for the watch: the row says which
    /// window and what the buffer holds, and the stop control's liveness comes
    /// from the same value so a stopped watch cannot leave a click behind.
    #[test]
    fn the_watch_mark_names_the_window_and_its_stop() {
        let idle = WatchMark::default();
        assert_eq!(idle.label(), "Not watching a window");
        assert!(!idle.can_stop(), "nothing to stop before a watch exists");

        let running = WatchMark {
            target: Some(nominated()),
            frames: 2,
            backing_off: false,
        };
        assert_eq!(
            running.label(),
            "Watching League of Legends — Game · 2 frames"
        );
        assert!(running.can_stop(), "a running watch offers its stop control");

        let empty = WatchMark {
            target: Some(nominated()),
            frames: 0,
            backing_off: true,
        };
        assert_eq!(
            empty.label(),
            "Watching League of Legends — Game · no frames yet · backing off",
            "an idle watch says it is idling instead of showing a stale count"
        );
    }

    #[test]
    fn watch_settings_clamp_the_frame_budget() {
        let mut settings = WatchSettings::default();
        assert_eq!(settings.interval_ms, DEFAULT_FRAME_INTERVAL_MS);
        settings.interval_ms = 10;
        settings.normalize();
        assert_eq!(settings.interval_ms, MIN_FRAME_INTERVAL_MS);
        settings.interval_ms = 1_000_000;
        settings.normalize();
        assert_eq!(settings.interval_ms, MAX_FRAME_INTERVAL_MS);
    }
}
