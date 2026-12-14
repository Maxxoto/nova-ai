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
}

impl Default for LiveContextSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            window_secs: default_window_secs(),
        }
    }
}

impl LiveContextSettings {
    /// Clamps a hand-edited `settings.json` into the range a buffer is honest
    /// in, the same way `Settings::normalize` bounds every other field.
    pub fn normalize(&mut self) {
        self.window_secs = self.window_secs.clamp(MIN_WINDOW_SECS, MAX_WINDOW_SECS);
    }

    pub fn window_ms(&self) -> u64 {
        self.window_secs * 1_000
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
}

impl LiveContext {
    pub fn new(window_ms: u64, interval_ms: u64) -> Self {
        Self {
            entries: VecDeque::new(),
            window_ms: window_ms.max(1),
            interval_ms: interval_ms.max(1),
            dropped: 0,
        }
    }

    /// The buffer the person's settings describe: their window, at the default
    /// one frame every two seconds.
    pub fn from_settings(settings: &Settings) -> Self {
        Self::new(settings.live_context.window_ms(), DEFAULT_INTERVAL_MS)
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
