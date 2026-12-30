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
use std::sync::Mutex;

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

/// The single key that opens the guide an answer cites while its HUD is up
/// (R5). One keystroke, not a click or a menu: the person is still looking at
/// the game and should not have to aim at a link.
pub const GUIDE_LINK_ACCELERATOR: &str = "Alt+Shift+G";

/// The guide URL an answer cites, if it cites one. Only `http(s)` links are
/// ever extracted, so a `javascript:` or `file:` string in an answer is not a
/// link waiting for a keystroke to fire it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuideLink {
    url: String,
}

impl GuideLink {
    /// The first openable `http(s)` URL the answer cites. Markdown
    /// `[label](https://…)`, angle-bracketed and bare URLs all read the same,
    /// and a sentence's trailing punctuation is not part of the link.
    pub fn from_answer(answer: &str) -> Option<Self> {
        cited_urls(answer)
            .into_iter()
            .next()
            .map(|url| Self { url: url.to_string() })
    }

    pub fn url(&self) -> &str {
        &self.url
    }
}

/// Scan an answer for `http://` / `https://` candidates, in order, keeping
/// only the ones [`is_openable_url`] accepts. The lowercased copy is used only
/// for offsets: ASCII lowercasing preserves every byte index in the original.
fn cited_urls(answer: &str) -> Vec<&str> {
    let lower = answer.to_ascii_lowercase();
    let mut urls = Vec::new();
    let mut cursor = 0usize;
    while cursor < lower.len() {
        let rest = &lower[cursor..];
        let next = match (rest.find("https://"), rest.find("http://")) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let Some(rel) = next else {
            break;
        };
        let start = cursor + rel;
        let tail = &answer[start..];
        let end = tail
            .char_indices()
            .find(|(_, c)| {
                c.is_whitespace()
                    || matches!(c, '"' | '\'' | '<' | '>' | '`' | ')' | ']' | '}')
            })
            .map(|(index, _)| index)
            .unwrap_or(tail.len());
        let mut candidate = &tail[..end];
        while let Some(last) = candidate.chars().last() {
            if matches!(last, '.' | ',' | ';' | ':' | '!' | '?') {
                candidate = &candidate[..candidate.len() - last.len_utf8()];
            } else {
                break;
            }
        }
        if is_openable_url(candidate) {
            urls.push(candidate);
        }
        cursor = start + 1;
        while cursor < answer.len() && !answer.is_char_boundary(cursor) {
            cursor += 1;
        }
    }
    urls
}

/// Whether `url` is an `http` or `https` URL a browser can be asked to open:
/// the scheme must be one of those two, case-insensitively, the rest must be
/// a single token with a non-empty host, and no control characters or shell-
/// or markup-looking delimiters may ride along.
pub fn is_openable_url(url: &str) -> bool {
    let trimmed = url.trim();
    let rest = if trimmed
        .get(..8)
        .map(|scheme| scheme.eq_ignore_ascii_case("https://"))
        .unwrap_or(false)
    {
        &trimmed[8..]
    } else if trimmed
        .get(..7)
        .map(|scheme| scheme.eq_ignore_ascii_case("http://"))
        .unwrap_or(false)
    {
        &trimmed[7..]
    } else {
        return false;
    };
    if rest.is_empty()
        || rest.chars().any(|c| {
            c.is_whitespace()
                || c.is_control()
                || matches!(c, '"' | '\'' | '<' | '>' | '`')
        })
    {
        return false;
    }
    let host_end = rest
        .find(|c| matches!(c, '/' | '?' | '#'))
        .unwrap_or(rest.len());
    let host = &rest[..host_end];
    if host.is_empty() || host.chars().all(|c| matches!(c, '.' | ':' | '-' | '_')) {
        return false;
    }
    true
}

/// Open exactly `url` through `opener`, refusing anything that is not
/// `http(s)` before the opener can run. The opener is a parameter so the gate
/// can prove the refusal and the single call without launching a browser.
pub fn open_guide_url<F>(url: &str, opener: F) -> Result<String, String>
where
    F: FnOnce(&str) -> Result<(), String>,
{
    let trimmed = url.trim();
    if !is_openable_url(trimmed) {
        return Err(format!("refusing to open non-http(s) guide link: {trimmed}"));
    }
    opener(trimmed)?;
    Ok(trimmed.to_string())
}

/// What the guide keystroke does with the answer on the HUD: find the cited
/// `http(s)` link and open it once. An answer with no link leaves the opener
/// untouched and says why in plain words.
pub fn open_cited_guide<F>(answer: &str, opener: F) -> Result<String, String>
where
    F: FnOnce(&str) -> Result<(), String>,
{
    let link = GuideLink::from_answer(answer)
        .ok_or_else(|| "this answer cites no http(s) guide link".to_string())?;
    open_guide_url(link.url(), opener)
}

/// The shipping opener: the platform's default browser. Only call this after
/// [`is_openable_url`] or through [`open_guide_url`] / [`open_cited_guide`].
pub fn open_url_in_browser(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    if !is_openable_url(trimmed) {
        return Err(format!("refusing to open non-http(s) guide link: {trimmed}"));
    }
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(target_os = "linux")]
    let program = "xdg-open";
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    return Err("opening a browser link is not supported on this platform".to_string());
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        std::process::Command::new(program)
            .arg(trimmed)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("could not open guide link: {e}"))
    }
}

/// The HUD's one-keystroke entry point: the UI hands over the answer it is
/// showing, and the shell opens the guide it cites (R5 of
/// `docs/prd/coach-the-game.md`).
#[tauri::command]
pub fn open_guide_link(answer: String) -> Result<String, String> {
    open_cited_guide(&answer, open_url_in_browser)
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

/// The one active watch, if any. The PRD watches one window at a time, so a
/// second start is refused rather than replacing a watch whose frames a
/// question may still be reading.
static ACTIVE_WATCH: Mutex<Option<Watcher>> = Mutex::new(None);

fn active_watch_slot() -> std::sync::MutexGuard<'static, Option<Watcher>> {
    // A poisoned lock still owns a usable slot; recover instead of panicking.
    ACTIVE_WATCH.lock().unwrap_or_else(|e| e.into_inner())
}

/// What a stop took away: the window it was watching, how many buffered
/// frames were dropped, and the stats the watch kept until it stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoppedWatch {
    pub target: WatchTarget,
    pub dropped_frames: usize,
    pub stats: WatchStats,
}

/// Starts watching one nominated window with the person's settings. Refuses a
/// second watch while one is active: watching is one window at a time, and a
/// silent replacement would lose the buffer under the running question.
pub fn start_watch(target: WatchTarget, settings: &WatchSettings) -> Result<(), String> {
    let mut slot = active_watch_slot();
    if slot.is_some() {
        return Err("a window is already being watched".to_string());
    }
    *slot = Some(Watcher::from_settings(target, settings));
    Ok(())
}

/// Whether a window is being watched right now — the state the tray mark and
/// the stop control read before they show anything.
pub fn is_watching() -> bool {
    active_watch_slot().is_some()
}

/// The window being watched, for the tray mark and the stop control.
pub fn watching_target() -> Option<WatchTarget> {
    active_watch_slot()
        .as_ref()
        .map(|watcher| watcher.target().clone())
}

/// Drives one tick of the active watch, if there is one. A captured frame is
/// published to the ask slot so the hotkey question reads the newest buffer;
/// a stopped watch returns `None` and stops ticking.
pub fn step_active<F>(now_ms: u64, capture: F) -> Option<Step>
where
    F: FnOnce(&WatchTarget) -> Result<WatchedFrame, CaptureError>,
{
    let mut slot = active_watch_slot();
    let watcher = slot.as_mut()?;
    let step = watcher.step(now_ms, capture);
    if matches!(step, Step::Captured(_)) {
        crate::ask::set_watch(watcher.target().clone(), watcher.buffer().snapshot());
    }
    Some(step)
}

/// Stops the active watch (R6): releases the watch from the slot, drops every
/// buffered frame, and clears the ask slot so nothing can answer from a watch
/// that is over. No capture record is written anywhere on this path — a
/// buffered frame is memory until the person explicitly saves one.
pub fn stop_watch() -> Option<StoppedWatch> {
    let mut watcher = { active_watch_slot().take()? };
    let dropped_frames = watcher.buffer().len();
    watcher.drop_frames();
    crate::ask::clear_watch();
    Some(StoppedWatch {
        target: watcher.target().clone(),
        dropped_frames,
        stats: watcher.stats(),
    })
}

/// Starts a watch and puts its mark and stop control on the tray. The single
/// entry point a shell caller uses, so the visible state cannot be skipped.
pub fn start_watching(
    app: &tauri::AppHandle,
    target: WatchTarget,
    settings: &WatchSettings,
) -> Result<(), String> {
    start_watch(target, settings)?;
    crate::tray::refresh_watch_lines(app);
    Ok(())
}

/// Stops the watch from the tray or a caller, then refreshes the tray lines so
/// the mark and stop control go away with the buffer.
pub fn stop_watching(app: &tauri::AppHandle) -> Option<StoppedWatch> {
    let stopped = stop_watch();
    crate::tray::refresh_watch_lines(app);
    stopped
}

/// The tray's watch mark and stop-control state: while a window is watched the
/// mark names it and the stop control is live; with nothing watched the line
/// says so plainly and the stop control is disabled.
pub fn watch_tray_lines(target: Option<&WatchTarget>) -> (String, bool) {
    match target {
        Some(target) => (format!("Watching — {}", target.label()), true),
        None => ("Not Watching".to_string(), false),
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
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
            layer: 0,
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

    #[test]
    fn guide_link_opens_only_http_urls() {
        use std::cell::RefCell;

        let opened: RefCell<Vec<String>> = RefCell::new(Vec::new());
        let opener = |url: &str| {
            opened.borrow_mut().push(url.to_string());
            Ok(())
        };

        let cited = "Vault the ledge now.\nGuide: https://guides.example/vault";
        assert_eq!(
            GuideLink::from_answer(cited).as_ref().map(GuideLink::url),
            Some("https://guides.example/vault")
        );
        assert_eq!(
            open_cited_guide(cited, opener),
            Ok("https://guides.example/vault".to_string())
        );
        assert_eq!(opened.borrow().as_slice(), ["https://guides.example/vault"]);

        let markdown = "See [the walkthrough](http://guides.example/start).";
        assert_eq!(
            open_cited_guide(markdown, opener),
            Ok("http://guides.example/start".to_string())
        );
        assert_eq!(opened.borrow().len(), 2);

        // Only http(s): schemes outside those two never reach the opener.
        let before = opened.borrow().len();
        for refused in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "data:text/html,<script>alert(1)</script>",
            "ftp://guides.example/file",
            "mailto:someone@example.com",
            "https://",
            "http://guides.example/has space",
        ] {
            assert!(
                open_guide_url(refused, opener).is_err(),
                "{refused} must not be openable"
            );
        }
        assert_eq!(opened.borrow().len(), before);
        assert!(!is_openable_url("javascript:alert(document.cookie)"));
        assert!(is_openable_url("https://guides.example/ok"));
        assert!(is_openable_url("HTTP://guides.example/ok"));
        assert_eq!(
            GuideLink::from_answer("try javascript:alert(1) instead"),
            None
        );
        assert!(open_cited_guide("no link in this answer", opener).is_err());
        assert_eq!(opened.borrow().len(), before);

        // A single keystroke: the guide key performs the open once, with the
        // URL the answer cited.
        assert_eq!(GUIDE_LINK_ACCELERATOR, "Alt+Shift+G");
        assert_eq!(
            opened.borrow().last().map(String::as_str),
            Some("http://guides.example/start")
        );
    }

    #[test]
    fn stopping_the_watch_drops_the_buffer() {
        use crate::capture_store::{local_day, local_utc_offset_secs, now_ms, CaptureStore};

        let _guard = crate::ask::WATCH_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let _ = stop_watch();
        let target = nominated();
        let settings = WatchSettings::default();
        start_watch(target.clone(), &settings).expect("a watch starts on the nominated window");
        assert!(is_watching());
        assert_eq!(watching_target().as_ref(), Some(&target));

        let (mark, stop_enabled) = watch_tray_lines(watching_target().as_ref());
        assert!(stop_enabled, "the stop control is live while watching");
        assert!(
            mark.contains("League of Legends") && mark.contains("Game"),
            "the tray mark names the watched window: {mark}"
        );

        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("store");
        let day = local_day(now_ms(), local_utc_offset_secs());
        assert_eq!(store.count_local_day(&day).expect("count"), 0);

        for tick in 0..=5u64 {
            match step_active(tick * 2_000, |_| Ok(frame(1920, 1080))) {
                Some(Step::Captured(_)) => {}
                other => panic!("expected a captured frame, got {other:?}"),
            }
        }
        let held = crate::ask::current_watch().expect("the watch publishes its frames");
        assert_eq!(
            held.frames.len(),
            WATCH_BUFFER_FRAMES,
            "the buffer filled and wrapped in memory"
        );
        assert_eq!(
            store.count_local_day(&day).expect("count"),
            0,
            "buffering frames writes no capture row to the store"
        );
        assert!(
            std::fs::read_dir(dir.path().join("captures"))
                .expect("captures dir")
                .next()
                .is_none(),
            "no frame reached the capture store before the user saved one"
        );

        let stopped = stop_watch().expect("the active watch stops");
        assert_eq!(stopped.target, target);
        assert_eq!(stopped.dropped_frames, WATCH_BUFFER_FRAMES);
        assert!(!is_watching(), "stopping releases the watch");
        assert!(watching_target().is_none());
        assert!(
            crate::ask::current_watch().is_none(),
            "stopping drops the buffer the next ask would have read"
        );
        let (mark, stop_enabled) = watch_tray_lines(None);
        assert_eq!(mark, "Not Watching");
        assert!(!stop_enabled, "the stop control is gone once nothing is watched");
        assert_eq!(store.count_local_day(&day).expect("count"), 0);
        assert!(stop_watch().is_none(), "a second stop does nothing");
    }
}
