//! The meeting prompt: detection produces a decision, never a recording.
//!
//! `meeting` can already tell a meeting window from any other window, and the
//! tray's one line is the only place that answer was ever shown — which meant a
//! call could be recording with nothing on screen saying so. This module is the
//! step between the two: when a rule matches a window and no meeting records,
//! the shell offers to record it, above every window, with the title the rule
//! matched and the answers **Record** and **Not now**. Nothing opens a
//! microphone until Record is the answer: the offer is a value, the prompt is a
//! window, and the start is `answer`'s only job.
//!
//! The second half is the other end of the same promise: once a meeting does
//! record, the shell says so on screen — a pill above every window with the
//! meeting's name, the clock and one **Stop** — so a recording is never a
//! microphone running under an unchanged desktop.
//!
//! R1, R2 and R3 of `docs/prd/notice-a-meeting.md`: the prompt, the pill, and
//! the *Not now* that is remembered per rule until that meeting is gone. R4 is
//! the third reason a match is not asked about — the user already switched
//! captures off, or set the app offline — and it states which of the two did it
//! instead of going quiet about the meeting it saw. The pill's own **Stop** is
//! R5: it ends the meeting through `meeting_capture::stop_meeting`, the one stop
//! the tray's item uses, so the partial transcript is kept and the note is filed
//! the same way from either route. One window per surface with dismissal at the
//! end is R6: each surface has its own label so a repeat raises the window it
//! already has, neither window ever takes the keyboard, and [`settle`] puts both
//! away from one decision the moment the meeting they name is gone.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;

use crate::capture::WindowMeta;
use crate::meeting::{matching_rule, MeetingRule};
use crate::meeting_recorder::MeetingIndicator;

/// The window's label, the same string the view is built from and the shell
/// raises — one window for the prompt, never a second copy of the offer.
pub const PROMPT_LABEL: &str = "meeting-prompt";

/// How a notice window is built, as values rather than as calls buried in a
/// builder: R6 says *one window each*, *never the keyboard* and *above
/// full-screen apps*, and this is what those words mean to AppKit. The two
/// constants below are the only description of the two windows, and each
/// builder reads its own, so a test pins the builder instead of describing it.
/// The label is part of the value because it is what makes the window single:
/// Tauri keys a window by its label, so building the same label twice re-uses
/// the window instead of stacking a second copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoticeWindow {
    /// The window's label — one per surface, and the key Tauri de-duplicates by.
    pub label: &'static str,
    /// Above ordinary windows, so the notice is not hidden behind the call.
    pub always_on_top: bool,
    /// Tagged onto a full-screen app's Space (the panel's collection
    /// behaviour, applied by `panel::raise_above_fullscreen`).
    pub joins_fullscreen_spaces: bool,
    /// False for both: the prompt is answered with the mouse and the pill is
    /// read, so neither may take the keyboard from the call it talks about.
    pub takes_focus: bool,
}

/// The prompt: one window, above everything, never the keyboard.
pub const PROMPT_WINDOW: NoticeWindow = NoticeWindow {
    label: PROMPT_LABEL,
    always_on_top: true,
    joins_fullscreen_spaces: true,
    takes_focus: false,
};

/// How often the shell looks for a meeting window. A rule matches a window that
/// is already open, so the poll is a poll of what a person sees, not of a call
/// event: five seconds is short enough to ask before the call is under way and
/// long enough that the list is not enumerated every frame.
pub const POLL_INTERVAL: Duration = Duration::from_secs(5);

/// The two answers, in the order the prompt draws them.
pub const RECORD_ACTION: &str = "Record";
pub const NOT_NOW_ACTION: &str = "Not now";

/// The prompt's size: a title, one line of explanation and the two buttons.
pub const PROMPT_W: f64 = 340.0;
pub const PROMPT_H: f64 = 148.0;

/// What the prompt asks, and what it offers. `actions` is part of the value so
/// the window and the decision cannot disagree about what the user is choosing
/// between; `rule` names the rule that matched, so the prompt can say why it
/// appeared instead of asking about an anonymous window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MeetingPrompt {
    /// The matched window's title — the meeting, as the user sees it.
    pub title: String,
    /// The rule that matched it: the user's own words, or the call app's name.
    pub rule: String,
    /// [`RECORD_ACTION`] and [`NOT_NOW_ACTION`], in that order.
    pub actions: [String; 2],
}

impl MeetingPrompt {
    fn new(title: impl Into<String>, rule: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            rule: rule.into(),
            actions: [RECORD_ACTION.to_string(), NOT_NOW_ACTION.to_string()],
        }
    }

    /// The action that records this meeting.
    pub fn record_action(&self) -> &str {
        &self.actions[0]
    }

    /// The action that leaves the meeting alone.
    pub fn not_now_action(&self) -> &str {
        &self.actions[1]
    }
}

/// The prompt due for this screen, or none. Pure: `recording` is passed in
/// because the recorder is the shell's state, and offering never touches it —
/// the value cannot start a meeting, only describe one worth asking about.
///
/// A window whose title is blank is not offered: the prompt's whole job is to
/// name the meeting, and a prompt with nothing in it asks about nothing.
pub fn prompt_for(
    windows: &[WindowMeta],
    rules: &[MeetingRule],
    recording: bool,
) -> Option<MeetingPrompt> {
    prompt_for_with(windows, rules, recording, &SessionDeclines::default())
}

/// The same offer, minus the rules this session already answered **Not now**
/// for: a dismissed prompt does not return on the next five-second poll, and a
/// decline that stopped matching a window has been pruned, so a new meeting of
/// that kind is asked about again.
pub fn prompt_for_with(
    windows: &[WindowMeta],
    rules: &[MeetingRule],
    recording: bool,
    declines: &SessionDeclines,
) -> Option<MeetingPrompt> {
    notice_for(windows, rules, recording, None, declines).offer().cloned()
}

/// Why a matched meeting is not being asked about: one of the two switches the
/// user already set, either of which means *record nothing* (R4).
///
/// The offer is the app's own initiative, so it is the app's job to respect a
/// switch the user flipped. What it must not do is go quiet about the meeting it
/// saw — a silence with no explanation is the same trust problem this PRD opens
/// with, one surface over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeHold {
    /// Tray → **Pause Captures** (`settings.pause_captures`).
    CapturesPaused,
    /// Tray → **Offline Mode** (`settings.offline`).
    Offline,
}

impl NoticeHold {
    /// The switch in force, if either. **Paused** wins when both are set: it is
    /// the narrower answer about recording, and a line naming offline would send
    /// the user to a switch that does not turn recording back on.
    pub fn of(paused: bool, offline: bool) -> Option<Self> {
        if paused {
            Some(Self::CapturesPaused)
        } else if offline {
            Some(Self::Offline)
        } else {
            None
        }
    }

    /// The switch in words — the same words the tray line and the log use, so
    /// two surfaces cannot name the same state differently.
    pub fn reason(&self) -> &'static str {
        match self {
            Self::CapturesPaused => crate::capture::PAUSED_WORDS,
            Self::Offline => "offline mode is on",
        }
    }
}

/// What one poll decided. `Held` is not a quieter `Offer`: it carries no
/// [`MeetingPrompt`], so no window can be built out of a match the user refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MeetingNotice {
    /// Nothing to say: no rule matched, a meeting already records, or this
    /// rule's meeting was answered **Not now** and has not ended.
    Idle,
    /// A match worth asking about, with the title and the two answers.
    Offer(MeetingPrompt),
    /// A match the shell will not ask about, and the switch that stopped it.
    Held {
        /// The meeting it would have asked about — the state names it, so the
        /// offer that never appeared is still a specific meeting.
        title: String,
        /// The rule that matched it, as [`MeetingPrompt::rule`] names it.
        rule: String,
        /// The switch in force (R4).
        hold: NoticeHold,
    },
}

impl MeetingNotice {
    /// The offer to put on screen, if this poll produced one — the only way a
    /// prompt window is ever built.
    pub fn offer(&self) -> Option<&MeetingPrompt> {
        match self {
            Self::Offer(prompt) => Some(prompt),
            _ => None,
        }
    }

    /// The switch holding a matched meeting back, if one is.
    pub fn hold(&self) -> Option<NoticeHold> {
        match self {
            Self::Held { hold, .. } => Some(*hold),
            _ => None,
        }
    }

    /// What a held match says on the tray: which meeting, and which switch
    /// stopped it. `None` when this poll holds nothing back.
    pub fn line(&self) -> Option<String> {
        match self {
            Self::Held { title, hold, .. } => {
                Some(format!("{title} — not recorded: {}", hold.reason()))
            }
            _ => None,
        }
    }
}

/// One poll's decision, in one place: recording outranks a match, a switch the
/// user set outranks the offer, *Not now* outranks the rule it answered, and a
/// window with no title names nothing worth asking about.
///
/// `hold` comes from the persisted settings ([`NoticeHold::of`]) so the poll
/// reads the same switches the tray draws; passing it in keeps the decision
/// pure and the test free of a running app.
pub fn notice_for(
    windows: &[WindowMeta],
    rules: &[MeetingRule],
    recording: bool,
    hold: Option<NoticeHold>,
    declines: &SessionDeclines,
) -> MeetingNotice {
    if recording {
        return MeetingNotice::Idle;
    }
    let Some((title, rule)) = first_match(windows, rules, declines) else {
        return MeetingNotice::Idle;
    };
    match hold {
        Some(hold) => MeetingNotice::Held { title, rule, hold },
        None => MeetingNotice::Offer(MeetingPrompt::new(title, rule)),
    }
}

/// The first window a rule matches, as its trimmed title and the rule's name,
/// skipping blank titles and the rules this session already answered **Not now**
/// for.
fn first_match(
    windows: &[WindowMeta],
    rules: &[MeetingRule],
    declines: &SessionDeclines,
) -> Option<(String, String)> {
    windows.iter().find_map(|window| {
        let title = window.title.trim();
        if title.is_empty() {
            return None;
        }
        let rule = matching_rule(&window.app, &window.title, rules)?;
        if declines.is_declined(&rule) {
            return None;
        }
        Some((title.to_string(), rule))
    })
}

/// The rules this session has been told **Not now** about, and the answer's
/// lifetime: until the meeting that was declined stops matching a window.
///
/// A prompt per poll would nag — the poll is every five seconds and a call has
/// many windows — so the answer outlives the prompt that carried it. It is not
/// remembered forever, though: a product whose prompt never returns has
/// silently turned itself off, which is the same silence this PRD opens with.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SessionDeclines {
    rules: BTreeSet<String>,
}

impl SessionDeclines {
    /// Remember **Not now** for the rule the offer named.
    pub fn decline(&mut self, rule: &str) {
        self.rules.insert(rule.to_string());
    }

    /// Whether the user already said **Not now** about this rule's meeting.
    pub fn is_declined(&self, rule: &str) -> bool {
        self.rules.contains(rule)
    }

    /// How many answers are currently held — the rule count the prompt is
    /// filtered by, exposed so the state can be read without peeking inside.
    pub fn len(&self) -> usize {
        self.rules.len()
    }

    /// Drops every answer whose meeting is no longer on screen: the rule is
    /// remembered exactly as long as the window it matched still matches. Called
    /// with each poll's window list, before the offer is computed, so a meeting
    /// that ended and a new one that starts are two different questions.
    pub fn prune(&mut self, windows: &[WindowMeta], rules: &[MeetingRule]) {
        let present: BTreeSet<String> = windows
            .iter()
            .filter_map(|window| matching_rule(&window.app, &window.title, rules))
            .collect();
        self.rules.retain(|rule| present.contains(rule));
    }
}

/// The session's answers, shared with the poll thread and the prompt's command:
/// a *Not now* answered in one thread must silence the next poll in the other.
static DECLINES: Mutex<Option<SessionDeclines>> = Mutex::new(None);

fn declines_slot() -> std::sync::MutexGuard<'static, Option<SessionDeclines>> {
    DECLINES.lock().unwrap_or_else(|e| e.into_inner())
}

fn declines() -> SessionDeclines {
    declines_slot().clone().unwrap_or_default()
}

fn decline_rule(rule: &str) {
    declines_slot()
        .get_or_insert_with(SessionDeclines::default)
        .decline(rule);
}

fn prune_declines(windows: &[WindowMeta], rules: &[MeetingRule]) {
    if let Some(held) = declines_slot().as_mut() {
        held.prune(windows, rules);
    }
}

/// What an answer starts, as the start path reads it: **Record** chooses to
/// record the meeting the prompt named — the title the note is filed under and
/// the rule the recording carries so a stop can answer this meeting — and
/// **Not now** chooses nothing at all. The answer still starts nothing — the
/// shell's `answer` performs the start, and only for `Some`.
pub fn chosen_start(offer: Option<&MeetingPrompt>, record: bool) -> Option<(String, String)> {
    if !record {
        return None;
    }
    offer.map(|prompt| (prompt.title.clone(), prompt.rule.clone()))
}

/// The offer currently on screen, if any: written before the window is built so
/// the view's first read finds it, and cleared when the prompt is answered or
/// replaced.
static OFFER: Mutex<Option<MeetingPrompt>> = Mutex::new(None);

fn offer_slot() -> std::sync::MutexGuard<'static, Option<MeetingPrompt>> {
    // A poisoned lock still owns a usable slot; recover instead of panic.
    OFFER.lock().unwrap_or_else(|e| e.into_inner())
}

fn offered() -> Option<MeetingPrompt> {
    offer_slot().clone()
}

/// The recording rules the poll loop carries between passes, so the first pass
/// after a recording stops can answer exactly the meeting that was recording —
/// not another meeting window that opened meanwhile and was never offered.
/// Every rule seen while a recording runs is kept, so a second meeting started
/// between two polls does not overwrite the one whose stop was not observed.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct RecordingStop {
    was_recording: bool,
    rules: BTreeSet<String>,
}

impl RecordingStop {
    /// Observe one poll's recording state. Returns the rules whose recordings
    /// just stopped, if any. The indicator names the rule while the recording
    /// runs; stopping clears the recorder, so the rules are remembered here.
    fn observe(&mut self, recording: bool, indicator: &MeetingIndicator) -> Vec<String> {
        if recording {
            self.was_recording = true;
            if !indicator.rule.is_empty() {
                self.rules.insert(indicator.rule.clone());
            }
            return Vec::new();
        }
        if self.was_recording {
            self.was_recording = false;
            return std::mem::take(&mut self.rules).into_iter().collect();
        }
        Vec::new()
    }
}

/// Starts the poll that turns a match into a prompt. One thread for the life of
/// the shell; a list that cannot be read (no Screen Recording permission) is
/// reported once rather than every five seconds.
pub fn watch(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        let mut reported = false;
        // The meeting that was recording, carried over so a stop answers it and
        // not every meeting window that happens to be on screen (see below).
        let mut stop = RecordingStop::default();
        // The switch the last poll stated, so a held match is written once
        // instead of every five seconds, and cleared when it stops holding.
        let mut stated: Option<NoticeHold> = None;
        loop {
            std::thread::sleep(POLL_INTERVAL);
            let recording = crate::meeting_recorder::is_recording();
            let indicator = crate::meeting_recorder::indicator();
            if recording {
                stop.observe(true, &indicator);
                // A recording started through some other route — the tray, the
                // panel — takes the prompt with it: an offer still on screen
                // would ask to record the meeting that already runs (R6).
                if offered().is_some() {
                    hide(&app);
                }
                continue;
            }
            // The same switches the tray draws (R4): a paused or offline shell
            // asks nothing, and says which of the two it was.
            let settings = crate::settings::load(&app);
            let hold = NoticeHold::of(settings.pause_captures, settings.offline);
            match crate::capture::windows() {
                Ok(windows) => {
                    reported = false;
                    // A recording just stopped (the pill's Stop, the tray, the
                    // panel). That stop answers the meeting it recorded, so the
                    // next poll does not immediately ask to record the meeting
                    // the user just stopped; the answer expires, like a *Not
                    // now*, when that window goes away.
                    for rule in stop.observe(false, &indicator) {
                        decline_rule(&rule);
                    }
                    // A decline expires with the meeting it declined, so the
                    // prune runs on every list and the offer sees the result.
                    prune_declines(&windows, &[]);
                    match notice_for(&windows, &[], false, hold, &declines()) {
                        MeetingNotice::Offer(prompt) => {
                            if stated.take().is_some() {
                                crate::tray::refresh_meeting_line(&app);
                            }
                            show(&app, prompt);
                        }
                        held @ MeetingNotice::Held { hold, .. } => {
                            // A prompt already on screen is withdrawn: the user
                            // switched this off, and an offer they answered no
                            // to is a microphone one click away.
                            settle(&app, &held, &indicator);
                            if stated != Some(hold) {
                                stated = Some(hold);
                                if let Some(line) = held.line() {
                                    crate::tray::note_meeting_hold(&app, &line);
                                }
                            }
                        }
                        MeetingNotice::Idle => {
                            // The meeting is gone — the call's window closed —
                            // so its prompt goes with it instead of waiting for
                            // a click nobody owes it (R6).
                            settle(&app, &MeetingNotice::Idle, &indicator);
                            if stated.take().is_some() {
                                crate::tray::refresh_meeting_line(&app);
                            }
                        }
                    }
                }
                Err(e) => {
                    if !reported {
                        reported = true;
                        eprintln!(
                            "ruoxi: meeting detection cannot read the window list: {e} \
                             (grant Screen Recording to Ruoxi)"
                        );
                    }
                }
            }
        }
    });
}

/// Puts the offer on screen above every window. A prompt already showing is
/// re-raised with the new meeting's words instead of building a second window —
/// one window for the prompt, whatever the poll sees.
pub fn show(app: &tauri::AppHandle, prompt: MeetingPrompt) {
    use tauri::{Emitter, Manager};

    {
        let mut slot = offer_slot();
        *slot = Some(prompt.clone());
    }
    let _ = app.emit_to(PROMPT_LABEL, "meeting:prompt", &prompt);

    if let Some(win) = app.get_webview_window(PROMPT_LABEL) {
        crate::panel::raise_above_fullscreen(app, &win, PROMPT_LABEL, None);
        return;
    }

    let built = tauri::WebviewWindowBuilder::new(
        app,
        PROMPT_WINDOW.label,
        tauri::WebviewUrl::App("index.html?view=meeting-prompt".into()),
    )
    .title("Ruoxi — record this meeting?")
    .inner_size(PROMPT_W, PROMPT_H)
    .resizable(false)
    .decorations(false)
    .transparent(true)
    .always_on_top(PROMPT_WINDOW.always_on_top)
    .skip_taskbar(true)
    .shadow(false)
    // The prompt asks; it never takes the keyboard. `accept_first_mouse` lets
    // the first click land on a button while the app keeps its focus.
    .focused(PROMPT_WINDOW.takes_focus)
    .accept_first_mouse(true)
    .visible(true)
    .build();

    match built {
        Ok(win) => {
            if PROMPT_WINDOW.joins_fullscreen_spaces {
                crate::panel::raise_above_fullscreen(app, &win, PROMPT_LABEL, None);
            }
        }
        Err(e) => {
            // No window, no offer: an offer nobody can answer is a microphone
            // waiting to be opened by nothing.
            offer_slot().take();
            eprintln!("ruoxi: meeting prompt window failed: {e}");
        }
    }
}

/// Takes the prompt off the screen without answering it. The window is hidden,
/// not destroyed: the next match re-uses it.
pub fn hide(app: &tauri::AppHandle) {
    use tauri::Manager;

    offer_slot().take();
    if let Some(win) = app.get_webview_window(PROMPT_LABEL) {
        let _ = win.hide();
    }
}

// ---- the indicator while a meeting records (R2) -----------------------------

/// The pill's window label, the same string its view is built from.
pub const INDICATOR_LABEL: &str = "meeting-indicator";

/// The pill's one control. The words are the shell's, so the view draws what
/// the value says instead of inventing a second vocabulary for the same act.
pub const STOP_ACTION: &str = "Stop";

/// The pill's size: one line of title, clock and the stop control.
pub const INDICATOR_W: f64 = 420.0;
pub const INDICATOR_H: f64 = 52.0;

/// The pill's window rules: above full-screen apps, never the keyboard, and one
/// label of its own so a long call cannot accumulate pills (R2, R6).
pub const PILL_WINDOW: NoticeWindow = NoticeWindow {
    label: INDICATOR_LABEL,
    always_on_top: true,
    joins_fullscreen_spaces: true,
    takes_focus: false,
};

/// What the pill says while a meeting records: the meeting's own name, when it
/// started (the view ticks the clock from this), and the control that ends it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MeetingPill {
    /// The meeting, as the note will be filed and the tray already names it.
    pub title: String,
    /// Epoch ms the recording started — what the clock counts from.
    pub started_ms: u64,
    /// [`STOP_ACTION`], the pill's only control.
    pub control: String,
    /// The shortcut that does the same thing ([`STOP_ACCELERATOR`]).
    pub shortcut: String,
}

impl MeetingPill {
    /// How long the call has run in whole seconds.
    pub fn elapsed_seconds(&self, now_ms: u64) -> u64 {
        now_ms.saturating_sub(self.started_ms) / 1000
    }

    /// The clock the pill shows: `m:ss`, and `h:mm:ss` once a call passes an
    /// hour — the same reading the panel's banner gives the same meeting.
    pub fn clock(&self, now_ms: u64) -> String {
        let seconds = self.elapsed_seconds(now_ms);
        let (hours, minutes, rest) = (seconds / 3600, (seconds % 3600) / 60, seconds % 60);
        if hours > 0 {
            format!("{hours}:{minutes:02}:{rest:02}")
        } else {
            format!("{minutes}:{rest:02}")
        }
    }
}

/// The pill due for this recorder state, or none. Pure, and read off the
/// recorder's own indicator: a meeting that is not running — or one that has
/// already ended — has nothing on screen, so the pill cannot outlive the audio
/// it describes.
pub fn pill_for(indicator: &MeetingIndicator) -> Option<MeetingPill> {
    pill_for_with_shortcut(indicator, &crate::hotkeys::active_dismiss_hotkey())
}

/// [`pill_for`] with the shortcut the shell registered, so a rebound dismiss
/// key is proved without installing a global in the test process.
pub fn pill_for_with_shortcut(
    indicator: &MeetingIndicator,
    shortcut: &str,
) -> Option<MeetingPill> {
    if !indicator.active || indicator.ended_ms.is_some() {
        return None;
    }
    Some(MeetingPill {
        title: indicator.title.clone(),
        started_ms: indicator.started_ms,
        control: STOP_ACTION.to_string(),
        shortcut: shortcut.to_string(),
    })
}

/// The pill currently on screen, if any: written before the window is built so
/// the view's first read finds it.
static PILL: Mutex<Option<MeetingPill>> = Mutex::new(None);

fn pill_slot() -> std::sync::MutexGuard<'static, Option<MeetingPill>> {
    PILL.lock().unwrap_or_else(|e| e.into_inner())
}

/// Puts the running meeting on screen, above every window, and re-uses the
/// window that is already there instead of stacking a second copy. Called by
/// the one path a meeting starts from (`meeting_capture::meeting_start`), so
/// the tray, the prompt's Record and any later route all raise the same pill.
pub fn show_indicator(app: &tauri::AppHandle, indicator: &MeetingIndicator) {
    use tauri::{Emitter, Manager};

    let Some(pill) = pill_for(indicator) else {
        hide_indicator(app);
        return;
    };

    {
        let mut slot = pill_slot();
        *slot = Some(pill.clone());
    }
    let _ = app.emit_to(INDICATOR_LABEL, "meeting:pill", &pill);

    if let Some(win) = app.get_webview_window(INDICATOR_LABEL) {
        if PILL_WINDOW.joins_fullscreen_spaces {
            crate::panel::raise_above_fullscreen(app, &win, INDICATOR_LABEL, None);
        } else {
            let _ = win.show();
        }
        return;
    }

    let built = tauri::WebviewWindowBuilder::new(
        app,
        INDICATOR_LABEL,
        tauri::WebviewUrl::App("index.html?view=meeting-indicator".into()),
    )
    .title("Ruoxi — recording")
    .inner_size(INDICATOR_W, INDICATOR_H)
    .resizable(false)
    .decorations(false)
    .transparent(true)
    .skip_taskbar(true)
    .shadow(false)
    // The pill is a state, not a question: it is read from the corner of the
    // screen and never takes the keyboard from the call it reports on.
    // `accept_first_mouse` lets Stop land on the first click anyway.
    .focused(PILL_WINDOW.takes_focus)
    .accept_first_mouse(true)
    .always_on_top(PILL_WINDOW.always_on_top)
    .visible(true)
    .build();

    match built {
        Ok(win) => {
            if PILL_WINDOW.joins_fullscreen_spaces {
                crate::panel::raise_above_fullscreen(app, &win, INDICATOR_LABEL, None);
            }
        }
        Err(e) => {
            pill_slot().take();
            eprintln!("ruoxi: meeting indicator window failed: {e}");
        }
    }
}

/// Takes the pill off the screen. The window is hidden, not destroyed: the next
/// recording re-uses it.
pub fn hide_indicator(app: &tauri::AppHandle) {
    use tauri::Manager;

    pill_slot().take();
    if let Some(win) = app.get_webview_window(INDICATOR_LABEL) {
        let _ = win.hide();
    }
}

/// Which of the two notice windows belongs on screen, decided from the poll's
/// notice and the recorder's own indicator.
///
/// This is R6 as a value instead of as a call site: a window is on screen only
/// while the meeting it names is. Pure, so the rule is read by a test rather
/// than trusted to every route remembering to dismiss what it raised.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NoticeOnScreen {
    /// The prompt, showing only while it asks about a meeting nobody records.
    pub prompt: bool,
    /// The pill, showing only while a meeting records.
    pub pill: bool,
}

pub fn on_screen(notice: &MeetingNotice, indicator: &MeetingIndicator) -> NoticeOnScreen {
    NoticeOnScreen {
        // An offer is a question about a meeting that is not running yet: an
        // answer has already been given once a recording exists, and a match
        // that stopped matching (`Idle`, `Held`) has nothing left to ask.
        prompt: notice.offer().is_some() && !indicator.active,
        // The pill is the running meeting's own indicator (R2), so it cannot
        // outlive the audio it reports.
        pill: pill_for(indicator).is_some(),
    }
}

/// The two notice windows, as the one call each decision becomes. Hiding is the
/// only half a running app and a test can share — showing builds an AppKit
/// window — so this is the seam that makes the dismissal provable instead of
/// asserted about a value.
pub trait NoticeWindows {
    /// Takes the prompt off screen.
    fn prompt_away(&self);
    /// Takes the pill off screen.
    fn pill_away(&self);
}

impl NoticeWindows for tauri::AppHandle {
    fn prompt_away(&self) {
        hide(self);
    }

    fn pill_away(&self) {
        hide_indicator(self);
    }
}

/// Puts both windows in the state [`on_screen`] decided: everything that no
/// longer belongs is taken off screen here, so no route has to remember to
/// dismiss what another route raised. The poll and every stop go through this,
/// which is how an ended meeting is dismissed without a second click (R6).
pub fn settle(app: &tauri::AppHandle, notice: &MeetingNotice, indicator: &MeetingIndicator) {
    settle_with(app, notice, indicator)
}

/// [`settle`] with the windows passed in: the same decision, applied to whatever
/// surface the shell opened or a test recorded. One body, so what a test proves
/// is what the app does.
pub fn settle_with(
    windows: &impl NoticeWindows,
    notice: &MeetingNotice,
    indicator: &MeetingIndicator,
) {
    let on = on_screen(notice, indicator);
    if !on.prompt {
        windows.prompt_away();
    }
    if !on.pill {
        windows.pill_away();
    }
}

/// The pill the view draws on mount — the window is built after the value is
/// stored, so a view that asks immediately sees it.
#[tauri::command]
pub fn meeting_indicator_state() -> Option<MeetingPill> {
    pill_slot().clone()
}

/// The pill's **Stop** control. It ends the meeting through the same path the
/// tray's stop and the panel's stop use, so nothing the transcriber already
/// heard is dropped and the note is filed exactly as it is from the menu, then
/// puts the pill away and answers the state the surfaces redraw from.
#[tauri::command]
pub fn meeting_indicator_stop(
    app: tauri::AppHandle,
) -> std::result::Result<crate::meeting_recorder::MeetingState, String> {
    let state = crate::meeting_capture::stop_meeting_notified(
        &app,
        crate::capture_store::now_ms(),
        |record| crate::meeting_capture::file_note(&app, record),
    );
    // The meeting this pill named has ended, so the pill goes with it: the same
    // decision every other stop reads (R6).
    settle(&app, &MeetingNotice::Idle, &state.indicator);
    crate::tray::refresh_meeting_line(&app);
    Ok(state)
}

/// The pill's stop without its window calls: the same
/// [`crate::meeting_capture::stop_meeting`] the tray's **Stop Meeting** performs,
/// with the note handed to `file_note` so the shell can fill in the vault and a
/// test can fill in a temp folder. Taking the windows out is what makes the pill's
/// stop provable without a running app; it changes nothing else about it.
pub fn stop_from_pill(
    ended_ms: u64,
    file_note: impl FnOnce(&crate::meeting_session::SessionRecord),
) -> crate::meeting_recorder::MeetingState {
    crate::meeting_capture::stop_meeting(ended_ms, file_note)
}

/// The prompt the view draws on mount — the window is built after the offer is
/// stored, so a view that asks immediately sees it. `None` when nothing is
/// being offered.
#[tauri::command]
pub fn meeting_prompt_state() -> Option<MeetingPrompt> {
    offered()
}

/// What an answer does with the offer, with the recorder start passed in as a
/// seam: **Not now** remembers the rule, **Record** hands the matched title and
/// rule to `start`, and no offer names nothing to start. The shell's command
/// passes [`crate::meeting_capture::meeting_start_with_rule`] here, so a test can
/// prove the call site passes the prompt's own rule without an AppHandle.
pub fn answer_choice(
    offer: Option<&MeetingPrompt>,
    record: bool,
    start: impl FnOnce(String, String) -> std::result::Result<(), String>,
) -> std::result::Result<bool, String> {
    // **Not now** is an answer the session keeps: the rule that asked is
    // remembered so the next poll does not ask it again, and the poll's prune
    // forgets it once that meeting is gone.
    if let (false, Some(prompt)) = (record, offer) {
        decline_rule(&prompt.rule);
    }

    let Some((title, rule)) = chosen_start(offer, record) else {
        return Ok(false);
    };
    start(title, rule)?;
    Ok(true)
}

/// The user's answer. **Record** starts the meeting under the title and rule the
/// prompt named, through the same path the tray uses; **Not now** only puts the
/// prompt away. Answers the state after the choice, so the view never guesses.
#[tauri::command]
pub fn meeting_prompt_answer(
    app: tauri::AppHandle,
    record: bool,
) -> std::result::Result<Option<MeetingPrompt>, String> {
    let offer = offered();
    hide(&app);
    let started = answer_choice(offer.as_ref(), record, |title, rule| {
        crate::meeting_capture::meeting_start_with_rule(app.clone(), Some(title), Some(rule))
            .map(|_| ())
    })?;
    if started {
        crate::tray::refresh_meeting_line(&app);
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(app: &str, title: &str) -> WindowMeta {
        WindowMeta {
            pid: 1,
            app: app.to_string(),
            title: title.to_string(),
            minimized: false,
            focused: true,
            x: 0,
            y: 0,
            w: 1280,
            h: 800,
            layer: 0,
        }
    }

    #[test]
    fn the_indicator_names_counts_and_stops() {
        // Nothing records, so nothing is on screen: an idle shell has no pill
        // to name a meeting it is not recording.
        assert!(pill_for(&MeetingIndicator::idle()).is_none());

        let started_ms = 1_767_000_000_000u64;
        let recording = MeetingIndicator {
            active: true,
            id: "meeting-1".to_string(),
            title: "Meet with Andi".to_string(),
            rule: "Google Meet".to_string(),
            started_ms,
            ended_ms: None,
            transcript_chunks: 3,
            sources: crate::meeting_recorder::MeetingSources::MicrophoneAndCallAudio,
        };
        let pill = pill_for(&recording).expect("a recording is on screen");

        // It names the meeting the tray and the note name, never a generic
        // "recording" — the pill's whole job is to say which call this is.
        assert_eq!(pill.title, "Meet with Andi");
        assert_eq!(pill.started_ms, started_ms);

        // It counts: from the recorder's own start, in m:ss, and h:mm:ss once
        // a call passes an hour.
        assert_eq!(pill.clock(started_ms), "0:00");
        assert_eq!(pill.clock(started_ms + 9_000), "0:09");
        assert_eq!(pill.clock(started_ms + 65_000), "1:05");
        assert_eq!(pill.clock(started_ms + 3_725_000), "1:02:05");
        assert_eq!(pill.elapsed_seconds(started_ms + 3_725_000), 3_725);
        // A clock cannot run before its meeting started.
        assert_eq!(pill.clock(started_ms - 60_000), "0:00");

        // It offers exactly one control — the stop the tray and the panel
        // already have, with the same shortcut — so the pill is not a fourth
        // vocabulary for ending a call.
        assert_eq!(pill.control, STOP_ACTION);
        assert_eq!(pill.control, "Stop");
        assert_eq!(pill.shortcut, crate::meeting_recorder::STOP_ACCELERATOR);

        // The window it draws in: above full-screen apps (top level plus the
        // panel's full-screen-auxiliary collection behaviour) and never the
        // keyboard, which is the rule R2 states in words.
        assert!(
            PILL_WINDOW.always_on_top,
            "the pill is above ordinary windows"
        );
        assert!(
            PILL_WINDOW.joins_fullscreen_spaces,
            "a call in a full-screen app still shows its indicator"
        );
        assert!(
            !PILL_WINDOW.takes_focus,
            "the pill is read, never typed into"
        );
        assert_eq!(INDICATOR_LABEL, "meeting-indicator");

        // A meeting that has ended has no pill, even before the recorder is
        // torn down: the pill cannot outlive the audio it describes.
        let ended = MeetingIndicator {
            ended_ms: Some(started_ms + 60_000),
            ..recording
        };
        assert!(pill_for(&ended).is_none());
    }

    #[test]
    fn the_pill_names_the_registered_dismiss_shortcut() {
        let recording = MeetingIndicator {
            active: true,
            id: "meeting-1".to_string(),
            title: "Meet with Andi".to_string(),
            rule: "Google Meet".to_string(),
            started_ms: 1_767_000_000_000,
            ended_ms: None,
            transcript_chunks: 0,
            sources: crate::meeting_recorder::MeetingSources::MicrophoneAndCallAudio,
        };
        let pill = pill_for_with_shortcut(&recording, "Ctrl+Shift+M")
            .expect("a recording is on screen");
        assert_eq!(
            pill.shortcut, "Ctrl+Shift+M",
            "the pill must advertise the shortcut the shell actually registered, not a stale default"
        );
    }

    #[test]
    fn a_match_offers_a_prompt_and_starts_nothing() {
        // The case installs nothing, but it reads the slot twice, so it takes
        // the same turn every case that drives the slot takes.
        let _turn = crate::meeting_recorder::exclusive_slot();
        // Holding the recorder slot makes another case's install wait instead
        // of racing the assertion: if offering touched the recorder, this
        // guard would see it, and if it left one behind, the slot would not be
        // empty at the end.
        let recorder = crate::meeting_recorder::slot_for_test();
        assert!(recorder.is_none(), "the case starts from an idle shell");

        let windows = [
            window("Notes", "Scratch"),
            window("Google Chrome", "Meet - abc-defg-hij - Google Chrome"),
        ];
        let prompt = prompt_for(&windows, &[], recorder.is_some())
            .expect("a meeting window on screen is offered");

        // The title the rule matched is what the prompt asks about, and the two
        // answers are the ones the window draws.
        assert_eq!(prompt.title, "Meet - abc-defg-hij - Google Chrome");
        assert_eq!(prompt.rule, "Google Meet");
        assert_eq!(prompt.record_action(), RECORD_ACTION);
        assert_eq!(prompt.not_now_action(), NOT_NOW_ACTION);
        assert_eq!(
            prompt.actions,
            ["Record".to_string(), "Not now".to_string()]
        );

        // Deciding is not starting: the recorder slot is exactly as it was, so
        // no microphone is open while the prompt is on screen.
        assert!(
            recorder.is_none(),
            "offering a prompt opens nothing; only Record does"
        );

        // And only Record is a decision to record: Not now chooses no start at
        // all, while Record carries both the title and the matched rule so the
        // stop can answer the meeting it recorded.
        assert_eq!(chosen_start(Some(&prompt), false), None);
        assert_eq!(
            chosen_start(Some(&prompt), true),
            Some((prompt.title.clone(), prompt.rule.clone()))
        );
        assert_eq!(chosen_start(None, true), None, "no offer, nothing to start");

        // A user rule names itself, so the prompt can say why it asked.
        let rules = [MeetingRule::new("Whereby", "")];
        let ruled = prompt_for(&[window("Whereby", "Daily standup")], &rules, false)
            .expect("a user rule matches");
        assert_eq!(ruled.rule, "Whereby");

        // Nothing is offered for a screen with no meeting, while one records,
        // or for a window whose title is blank — there is nothing to name.
        assert!(prompt_for(&[window("Finder", "Documents")], &[], false).is_none());
        assert!(prompt_for(&windows, &[], true).is_none());
        assert!(prompt_for(&[window("zoom.us", "   ")], &[], false).is_none());

        drop(recorder);
    }

    #[test]
    fn no_offer_while_paused_or_offline() {
        let meet = [window(
            "Google Chrome",
            "Meet - abc-defg-hij - Google Chrome",
        )];
        let answered_nothing = SessionDeclines::default();

        // With neither switch set, the same match is the offer R1 already made:
        // R4 adds a reason to stay quiet, it does not change the reason to ask.
        let free = notice_for(&meet, &[], false, NoticeHold::of(false, false), &answered_nothing);
        assert!(matches!(free, MeetingNotice::Offer(_)));
        assert_eq!(free.line(), None, "an offer is not a held match");

        // **Pause Captures** is on: the meeting is seen, no prompt is built from
        // it — so no window, and nothing one click away from a microphone — and
        // the state names the meeting and the switch that stopped it.
        let paused = notice_for(&meet, &[], false, NoticeHold::of(true, false), &answered_nothing);
        assert!(paused.offer().is_none(), "a paused shell asks nothing");
        assert_eq!(paused.hold(), Some(NoticeHold::CapturesPaused));
        let paused_line = paused.line().expect("a held match is still stated");
        assert!(
            paused_line.contains("Meet - abc-defg-hij - Google Chrome"),
            "the state names the meeting the prompt would have asked about: {paused_line}"
        );
        assert_eq!(NoticeHold::CapturesPaused.reason(), "captures are paused");
        assert!(paused_line.contains("captures are paused"), "{paused_line}");

        // **Offline Mode** refuses the same way and says so in its own words —
        // a line naming the wrong switch sends the user to a control that does
        // not turn recording back on.
        let offline = notice_for(&meet, &[], false, NoticeHold::of(false, true), &answered_nothing);
        assert!(offline.offer().is_none());
        assert_eq!(offline.hold(), Some(NoticeHold::Offline));
        assert_eq!(NoticeHold::Offline.reason(), "offline mode is on");
        assert!(offline
            .line()
            .expect("a held match is stated")
            .contains("offline mode is on"));

        // Both on names the narrower one: pausing is what stops recording, so
        // that is the switch the line sends the user back to.
        assert_eq!(NoticeHold::of(true, true), Some(NoticeHold::CapturesPaused));
        assert_eq!(NoticeHold::of(false, false), None);

        // A fresh install starts offline (privacy default), so its first match
        // is held rather than offered until the switch is turned off.
        let fresh = crate::settings::Settings::default();
        assert_eq!(
            NoticeHold::of(fresh.pause_captures, fresh.offline),
            Some(NoticeHold::Offline)
        );

        // A held match records nothing, so there is no recording state for a
        // pill to describe: the only state a held poll produces is `Held`, and
        // it carries no prompt a window could be built from.
        assert!(matches!(
            notice_for(&meet, &[], false, NoticeHold::of(true, true), &answered_nothing),
            MeetingNotice::Held { .. }
        ));

        // The hold is a third reason to stay quiet, not a replacement for the
        // two that were already there: recording still outranks it, and a rule
        // answered **Not now** is still not asked again under either switch.
        assert!(notice_for(
            &meet,
            &[],
            true,
            NoticeHold::of(true, false),
            &answered_nothing
        )
        .offer()
        .is_none());
        let mut declines = SessionDeclines::default();
        declines.decline("Google Meet");
        assert_eq!(
            notice_for(&meet, &[], false, NoticeHold::of(true, false), &declines),
            MeetingNotice::Idle,
            "an answered meeting is not held — it is not a question any more"
        );

        // Nothing on screen matches, so nothing is held either: there is no
        // meeting to name.
        assert_eq!(
            notice_for(
                &[window("Finder", "Documents")],
                &[],
                false,
                NoticeHold::of(true, false),
                &answered_nothing
            ),
            MeetingNotice::Idle
        );
    }

    #[test]
    fn not_now_is_remembered_per_rule_for_the_session() {
        let meet = [window(
            "Google Chrome",
            "Meet - abc-defg-hij - Google Chrome",
        )];
        let zoom = [window("zoom.us", "Zoom Meeting")];
        let none = [window("Finder", "Documents")];

        let mut declines = SessionDeclines::default();
        assert_eq!(declines.len(), 0, "a fresh session has answered nothing");

        // The meeting is on screen and nobody has answered yet, so it is asked
        // about.
        let offer = prompt_for_with(&meet, &[], false, &declines)
            .expect("an unanswered meeting is offered");
        assert_eq!(offer.rule, "Google Meet");

        // **Not now** is remembered for the rule that asked. The next poll sees
        // the same meeting and stays quiet instead of nagging every five
        // seconds.
        declines.decline(&offer.rule);
        assert!(declines.is_declined("Google Meet"));
        declines.prune(&meet, &[]);
        assert!(
            declines.is_declined("Google Meet"),
            "the meeting still runs"
        );
        assert!(
            prompt_for_with(&meet, &[], false, &declines).is_none(),
            "a dismissed prompt does not return while its meeting is open"
        );

        // It is per rule, not per session: a different call app is still asked
        // about, and its own answer is remembered separately.
        let other = prompt_for_with(&zoom, &[], false, &declines)
            .expect("another rule's meeting is a separate question");
        assert_eq!(other.rule, "Zoom");
        declines.decline(&other.rule);
        assert_eq!(declines.len(), 2);
        assert!(prompt_for_with(&zoom, &[], false, &declines).is_none());

        // A user rule answers under its own name, so a decline names it too.
        let rules = [MeetingRule::new("Whereby", "")];
        let ruled = prompt_for_with(
            &[window("Whereby", "Daily standup")],
            &rules,
            false,
            &declines,
        )
        .expect("an unanswered user rule is offered");
        assert_eq!(ruled.rule, "Whereby");
        declines.decline(&ruled.rule);
        assert!(prompt_for_with(
            &[window("Whereby", "Daily standup")],
            &rules,
            false,
            &declines
        )
        .is_none());

        // Both meetings end: no window matches either rule any more, so the
        // answers expire with the meetings they declined.
        declines.prune(&none, &[]);
        assert_eq!(
            declines.len(),
            0,
            "a decline lasts only as long as its meeting"
        );

        // A new match is a new question, and recording still outranks asking.
        assert!(prompt_for_with(&meet, &[], false, &declines).is_some());
        assert!(prompt_for_with(&meet, &[], true, &declines).is_none());
        assert!(prompt_for_with(&zoom, &[], false, &declines).is_some());
    }

    #[test]
    fn stopping_a_meeting_does_not_ask_about_it_again() {
        let meet = [window(
            "Google Chrome",
            "Meet - abc-defg-hij - Google Chrome",
        )];
        let zoom = [window("zoom.us", "Zoom Meeting")];
        let both = [
            window("Google Chrome", "Meet - abc-defg-hij - Google Chrome"),
            window("zoom.us", "Zoom Meeting"),
        ];

        // An open meeting nobody has answered is offered.
        let mut declines = SessionDeclines::default();
        assert!(prompt_for_with(&meet, &[], false, &declines).is_some());

        // The watch transition carries the recording's own rule: an ordinary
        // non-recording poll answers nothing, and starting a recording does not
        // answer it while it still runs.
        let mut stop = RecordingStop::default();
        let recording = MeetingIndicator {
            active: true,
            title: "Meet - abc-defg-hij - Google Chrome".to_string(),
            rule: "Google Meet".to_string(),
            ..MeetingIndicator::idle()
        };
        let idle = MeetingIndicator::idle();
        assert!(stop.observe(false, &idle).is_empty());
        assert!(stop.observe(true, &recording).is_empty());

        // Stopping its recording answers exactly the rule that was recording,
        // so the next poll does not immediately ask to record the meeting the
        // user just stopped.
        let stopped = stop.observe(false, &idle);
        assert_eq!(stopped, vec!["Google Meet".to_string()]);
        for rule in &stopped {
            declines.decline(rule);
        }
        declines.prune(&meet, &[]);
        assert!(declines.is_declined("Google Meet"));
        assert!(prompt_for_with(&meet, &[], false, &declines).is_none());

        // A second meeting window that opened during the recording was never
        // offered, so the stop must not silence it: only the recording rule is
        // declined.
        declines.prune(&both, &[]);
        assert!(declines.is_declined("Google Meet"));
        assert!(!declines.is_declined("Zoom"));
        assert_eq!(
            prompt_for_with(&both, &[], false, &declines).map(|p| p.rule),
            Some("Zoom".to_string()),
            "the other meeting still asks"
        );
        assert!(
            stop.observe(false, &idle).is_empty(),
            "the stop is answered once"
        );

        // A meeting that starts and stops between two polls replaces the
        // recording without the loop seeing an idle poll: both rules are
        // answered, so neither stopped meeting is offered again.
        let zoom_recording = MeetingIndicator {
            rule: "Zoom".to_string(),
            ..recording.clone()
        };
        let mut back_to_back = RecordingStop::default();
        assert!(back_to_back.observe(true, &recording).is_empty());
        assert!(back_to_back.observe(true, &zoom_recording).is_empty());
        let stopped = back_to_back.observe(false, &idle);
        assert!(stopped.contains(&"Google Meet".to_string()));
        assert!(stopped.contains(&"Zoom".to_string()));

        // The hold expires with that meeting, exactly like a *Not now*: once
        // the window goes away, a new meeting asks again.
        declines.prune(&zoom, &[]);
        assert_eq!(declines.len(), 0);
        assert!(prompt_for_with(&meet, &[], false, &declines).is_some());
    }

    #[test]
    fn a_prompt_started_meeting_stops_without_asking_again() {
        let _turn = crate::meeting_recorder::exclusive_slot();
        let _ = crate::meeting_recorder::take_active();

        let meet = [window(
            "Google Chrome",
            "Meet - abc-defg-hij - Google Chrome",
        )];
        let prompt = prompt_for(&meet, &[], false).expect("a meeting window is offered");

        // Answering Record goes through the same hand-off the command uses,
        // carrying the prompt's title and matched rule into the recording, so
        // the stop can answer the meeting that was recorded.
        let mut handed_off = None;
        let started = answer_choice(Some(&prompt), true, |title, rule| {
            handed_off = Some((title, rule));
            Ok(())
        })
        .expect("Record starts the offered meeting");
        assert!(started);
        let (title, rule) = handed_off.expect("the call site receives the prompt's title and rule");
        assert_eq!(title, prompt.title);
        assert_eq!(rule, prompt.rule);
        let dir = tempfile::tempdir().expect("tempdir");
        let recorder = crate::meeting_recorder::MeetingRecorder::start(
            dir.path(),
            &crate::meeting_capture::recorded_rule(Some(&rule), &meet),
            title,
            1_700_000_000_000,
            Box::new(|_| String::new()),
        )
        .expect("start");
        let recording = recorder.indicator().clone();
        assert_eq!(
            recording.rule, "Google Meet",
            "the recording carries the prompt's rule, not the manual default"
        );

        let mut stop = RecordingStop::default();
        assert!(stop.observe(true, &recording).is_empty());
        let stopped = stop.observe(false, &MeetingIndicator::idle());
        assert_eq!(stopped, vec!["Google Meet".to_string()]);
        let mut declines = SessionDeclines::default();
        for rule in &stopped {
            declines.decline(rule);
        }
        declines.prune(&meet, &[]);
        assert!(
            prompt_for_with(&meet, &[], false, &declines).is_none(),
            "stopping the meeting that was just offered does not ask about it again"
        );
    }

    #[test]
    fn the_notice_windows_never_take_focus() {
        // One window per surface. Tauri keys a window by its label, so a label
        // of its own is what keeps the second offer — or the second recording —
        // from stacking a copy over the window already there.
        assert_eq!(PROMPT_WINDOW.label, PROMPT_LABEL);
        assert_eq!(PILL_WINDOW.label, INDICATOR_LABEL);
        assert_ne!(
            PROMPT_WINDOW.label, PILL_WINDOW.label,
            "the prompt and the pill are two windows, never one shared slot"
        );

        // Neither takes the keyboard: the prompt is answered with the mouse
        // while the call keeps its focus, and the pill is read, never typed
        // into. Both stay above ordinary and full-screen windows.
        for window in [PROMPT_WINDOW, PILL_WINDOW] {
            assert!(!window.takes_focus, "{} must not take focus", window.label);
            assert!(
                window.always_on_top,
                "{} is above ordinary windows",
                window.label
            );
            assert!(
                window.joins_fullscreen_spaces,
                "{} is raised onto a full-screen Space",
                window.label
            );
        }

        // Nothing matched and nothing records: no notice window at all.
        let idle = MeetingIndicator::idle();
        assert_eq!(
            on_screen(&MeetingNotice::Idle, &idle),
            NoticeOnScreen::default()
        );

        // A match raises the prompt, and only the prompt.
        let offer = MeetingNotice::Offer(MeetingPrompt::new("Meet with Andi", "Google Meet"));
        assert_eq!(
            on_screen(&offer, &idle),
            NoticeOnScreen {
                prompt: true,
                pill: false
            }
        );

        // A recording raises the pill and takes the prompt away even though the
        // call's window still matches: two answers to one meeting is one too
        // many.
        let started_ms = 1_767_000_000_000u64;
        let recording = MeetingIndicator {
            active: true,
            id: "meeting-1".to_string(),
            title: "Meet with Andi".to_string(),
            rule: "Google Meet".to_string(),
            started_ms,
            ended_ms: None,
            transcript_chunks: 2,
            sources: crate::meeting_recorder::MeetingSources::MicrophoneAndCallAudio,
        };
        assert_eq!(
            on_screen(&offer, &recording),
            NoticeOnScreen {
                prompt: false,
                pill: true
            }
        );

        // The meeting ends — the stop, or the call's own window closing — and
        // both windows go with it: a second click to dismiss a window naming a
        // meeting nobody is in is what this requirement removes.
        let ended = MeetingIndicator {
            ended_ms: Some(started_ms + 60_000),
            ..recording.clone()
        };
        assert_eq!(
            on_screen(&offer, &ended),
            NoticeOnScreen::default(),
            "an ended meeting takes both windows with it"
        );
        assert_eq!(on_screen(&MeetingNotice::Idle, &ended), NoticeOnScreen::default());

        // A held match is a tray line, never a window (R4).
        let held = MeetingNotice::Held {
            title: "Meet with Andi".to_string(),
            rule: "Google Meet".to_string(),
            hold: NoticeHold::CapturesPaused,
        };
        assert_eq!(on_screen(&held, &idle), NoticeOnScreen::default());

        // The decision is not decoration: it is applied to the windows by the
        // one settle call, which is what the poll and every stop run. A running
        // meeting dismisses the prompt; an ended one dismisses both.
        let windows = FakeWindows::default();
        settle_with(&windows, &offer, &recording);
        assert_eq!(windows.prompt_hidden.get(), 1, "the prompt goes when it records");
        assert_eq!(windows.pill_hidden.get(), 0, "the pill stays while it records");

        let windows = FakeWindows::default();
        settle_with(&windows, &MeetingNotice::Idle, &ended);
        assert_eq!(
            windows.prompt_hidden.get(),
            1,
            "the prompt leaves with the meeting, no second click"
        );
        assert_eq!(
            windows.pill_hidden.get(),
            1,
            "the pill leaves with the meeting, no second click"
        );
    }

    /// Two windows, and a count of what was taken off them, so the settle call
    /// is proved on the call it makes instead of on the value it read.
    #[derive(Default)]
    struct FakeWindows {
        prompt_hidden: std::cell::Cell<usize>,
        pill_hidden: std::cell::Cell<usize>,
    }

    impl NoticeWindows for FakeWindows {
        fn prompt_away(&self) {
            self.prompt_hidden.set(self.prompt_hidden.get() + 1);
        }

        fn pill_away(&self) {
            self.pill_hidden.set(self.pill_hidden.get() + 1);
        }
    }

    /// A 440 Hz tone at half scale: loud enough that the recorder treats the
    /// window as speech instead of room tone.
    fn tone(seconds: f32) -> Vec<f32> {
        use std::f32::consts::TAU;
        let rate = crate::voice::TARGET_RATE as f32;
        let count = (seconds * rate) as usize;
        (0..count)
            .map(|i| (TAU * 440.0 * i as f32 / rate).sin() * 0.5)
            .collect()
    }

    #[test]
    fn indicator_stop_keeps_the_partial_transcript() {
        // The shell has one recorder slot and this case fills it, so it takes
        // the test-only turn every case that installs a meeting waits for.
        let _slot = crate::meeting_recorder::exclusive_slot();

        let store = tempfile::tempdir().expect("store root");
        let vault = tempfile::tempdir().expect("vault");
        let started_ms = 1_767_000_000_000u64;
        let title = "Meet with Andi";

        // A meeting the pill is naming: the model seam is a stub, so the lines
        // the transcript holds are the ones this case put there.
        let transcribe: crate::meeting_recorder::Transcribe =
            Box::new(|_: &[f32]| "we ship on Friday".to_string());
        let mut recorder = crate::meeting_recorder::MeetingRecorder::start(
            store.path(),
            crate::meeting_capture::MANUAL_RULE,
            title,
            started_ms,
            transcribe,
        )
        .expect("a meeting starts");
        let id = recorder.id().to_string();
        recorder
            .push_audio(&tone(10.0))
            .expect("ten seconds of audio");
        // The model is a thread of its own, so the window is heard once the
        // reader has finished it — the same wait a stop makes before closing.
        recorder.settle();
        assert_eq!(
            recorder.indicator().transcript_chunks,
            1,
            "the transcript is partial while the call runs, never held in memory"
        );
        let running = pill_for(recorder.indicator()).expect("a running meeting has a pill");
        assert_eq!(running.control, STOP_ACTION, "the pill offers its own stop");
        assert_eq!(running.title, title);
        crate::meeting_recorder::install(recorder).expect("the shell takes the meeting");

        // Four more seconds nobody has heard yet: the seconds between the last
        // full window and the press are what a stop has to keep.
        crate::meeting_recorder::push_audio(&tone(4.0));
        assert!(crate::meeting_recorder::is_recording());

        // The pill's own control ends the meeting. The note the stop owes is
        // filed from the closed record, the way the tray's stop files it.
        let ended_ms = started_ms + 14_000;
        let mut noted: Option<std::path::PathBuf> = None;
        let state = stop_from_pill(ended_ms, |record| {
            noted = Some(
                crate::meeting_note::write(store.path(), vault.path(), title, record)
                    .expect("the stop files the note"),
            );
        });

        // It stopped, and it released the shell: no meeting is left running
        // behind a pill that is no longer on screen.
        assert!(!state.indicator.active, "the meeting ended: {state:?}");
        assert_eq!(state.label, "Not recording");
        assert!(
            !crate::meeting_recorder::is_recording(),
            "the pill's stop releases the recorder slot"
        );

        // The partial transcript survived, and the tail nobody had heard before
        // the press was transcribed on the way out: both lines are on disk, in
        // the order they were heard, which is what a stop must never trade away.
        let kept = crate::meeting_note::transcript(store.path(), &id).expect("transcript");
        assert_eq!(kept.len(), 2, "nothing heard before the stop was lost");
        assert!(kept[0].text.contains("we ship on Friday"));
        assert!(kept[1].text.contains("we ship on Friday"));

        // And the note is filed from that record: the day's note carries the
        // meeting's section and the lines the pill's stop kept, exactly as the
        // tray's stop writes it.
        let path = noted.expect("the pill's stop files the note");
        let note = std::fs::read_to_string(&path).expect("the note is on disk");
        assert!(note.contains("## Meet with Andi"), "{note}");
        assert!(note.contains("- we ship on Friday [00:00]"), "{note}");
        assert!(note.contains("- we ship on Friday [00:08]"), "{note}");
    }
}
