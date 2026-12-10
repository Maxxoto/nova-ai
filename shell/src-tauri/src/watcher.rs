//! Watching one nominated window instead of shooting it (R1 of
//! `docs/prd/coach-the-game.md`): the frame budget and the record of what it
//! threw away.
//!
//! A `screencapture`-style one-shot is aimed by a person and costs a drag; a
//! watch is aimed once, by naming a window, and then ticks on its own. What
//! keeps that from becoming a screen recorder is the budget: the loop may tick
//! as often as it likes, but only a tick [`FrameBudget::allows`] admits reaches
//! the capture, and every tick it refused is counted with its reason. Nothing
//! here decides *when* to tick — the caller owns the clock, and hands each tick
//! the wall-clock milliseconds it happened at, which is what makes the budget
//! provable without a sleep.
//!
//! The frame itself is a PNG in memory and nothing else: this module knows no
//! store, so a watched frame cannot land on disk by accident. Writing one is
//! the user's choice, in a later requirement.

use std::collections::BTreeMap;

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

fn default_interval_ms() -> u64 {
    DEFAULT_FRAME_INTERVAL_MS
}

/// The person's watch settings. Only the budget so far; the ask mode (R4 of
/// `docs/prd/coach-the-game.md`) joins it there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchSettings {
    #[serde(default = "default_interval_ms")]
    pub interval_ms: u64,
}

impl Default for WatchSettings {
    fn default() -> Self {
        Self {
            interval_ms: default_interval_ms(),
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

/// Why a tick did not take a frame. R2's focus backoff adds its own reason here
/// rather than reusing this one: a frame dropped because the window was hidden
/// says something different from one dropped because it was too soon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DropReason {
    Budget,
}

impl DropReason {
    pub fn as_str(self) -> &'static str {
        match self {
            DropReason::Budget => "budget",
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

/// One watch of one nominated window.
#[derive(Debug)]
pub struct Watcher {
    target: WatchTarget,
    budget: FrameBudget,
    last_capture_ms: Option<u64>,
    stats: WatchStats,
}

impl Watcher {
    pub fn new(target: WatchTarget, budget: FrameBudget) -> Self {
        Self {
            target,
            budget,
            last_capture_ms: None,
            stats: WatchStats::default(),
        }
    }

    /// A watch configured by the person's settings: the budget is theirs, the
    /// window is the one they nominated.
    pub fn from_settings(target: WatchTarget, settings: &Settings) -> Self {
        Self::new(target, settings.watch.frame_budget())
    }

    pub fn target(&self) -> &WatchTarget {
        &self.target
    }

    pub fn budget(&self) -> FrameBudget {
        self.budget
    }

    pub fn stats(&self) -> WatchStats {
        self.stats.clone()
    }

    /// The tick at `now_ms`: take a frame through `capture` when the budget
    /// admits one, otherwise record the refusal.
    ///
    /// `capture` is the caller's path to the pixels — the shell passes the
    /// window capture, the test passes a counter — so the budget is the only
    /// thing this module decides, and it is provable without a display.
    pub fn step<F>(&mut self, now_ms: u64, capture: F) -> Step
    where
        F: FnOnce(&WatchTarget) -> Result<WatchedFrame, CaptureError>,
    {
        if !self.budget.allows(self.last_capture_ms, now_ms) {
            *self.stats.dropped.entry(DropReason::Budget).or_insert(0) += 1;
            return Step::Dropped(DropReason::Budget);
        }

        match capture(&self.target) {
            Ok(mut frame) => {
                frame.at_ms = now_ms;
                self.last_capture_ms = Some(now_ms);
                self.stats.captured += 1;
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
