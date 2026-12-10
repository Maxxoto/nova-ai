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
//! R1 of `docs/prd/notice-a-meeting.md`. The indicator while a call records is
//! R2, the remembered *Not now* is R3, and the paused/offline refusal is R4 —
//! none of them live here yet.

use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;

use crate::capture::WindowMeta;
use crate::meeting::{matching_rule, MeetingRule};

/// The window's label, the same string the view is built from and the shell
/// raises — one window for the prompt, never a second copy of the offer.
pub const PROMPT_LABEL: &str = "meeting-prompt";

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
    if recording {
        return None;
    }
    windows.iter().find_map(|window| {
        let title = window.title.trim();
        if title.is_empty() {
            return None;
        }
        matching_rule(&window.app, &window.title, rules)
            .map(|rule| MeetingPrompt::new(title, rule))
    })
}

/// What an answer means, as the start path reads it: **Record** chooses to
/// record the meeting the prompt named (the title the note is filed under), and
/// **Not now** chooses nothing at all. The answer still starts nothing — the
/// shell's `answer` performs the start, and only for `Some`.
pub fn chosen_title(offer: Option<&MeetingPrompt>, record: bool) -> Option<String> {
    if !record {
        return None;
    }
    offer.map(|prompt| prompt.title.clone())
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

/// Starts the poll that turns a match into a prompt. One thread for the life of
/// the shell; a list that cannot be read (no Screen Recording permission) is
/// reported once rather than every five seconds.
pub fn watch(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        let mut reported = false;
        loop {
            std::thread::sleep(POLL_INTERVAL);
            if crate::meeting_recorder::is_recording() {
                continue;
            }
            match crate::capture::windows() {
                Ok(windows) => {
                    reported = false;
                    if let Some(prompt) = prompt_for(&windows, &[], false) {
                        show(&app, prompt);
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
        PROMPT_LABEL,
        tauri::WebviewUrl::App("index.html?view=meeting-prompt".into()),
    )
    .title("Ruoxi — record this meeting?")
    .inner_size(PROMPT_W, PROMPT_H)
    .resizable(false)
    .decorations(false)
    .transparent(true)
    .always_on_top(true)
    .skip_taskbar(true)
    .shadow(false)
    // The prompt asks; it never takes the keyboard. `accept_first_mouse` lets
    // the first click land on a button while the app keeps its focus.
    .focused(false)
    .accept_first_mouse(true)
    .visible(true)
    .build();

    match built {
        Ok(win) => crate::panel::raise_above_fullscreen(app, &win, PROMPT_LABEL, None),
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

/// The prompt the view draws on mount — the window is built after the offer is
/// stored, so a view that asks immediately sees it. `None` when nothing is
/// being offered.
#[tauri::command]
pub fn meeting_prompt_state() -> Option<MeetingPrompt> {
    offered()
}

/// The user's answer. **Record** starts the meeting under the title the prompt
/// named, through the same path the tray uses; **Not now** only puts the prompt
/// away. Answers the state after the choice, so the view never guesses.
#[tauri::command]
pub fn meeting_prompt_answer(
    app: tauri::AppHandle,
    record: bool,
) -> std::result::Result<Option<MeetingPrompt>, String> {
    let offer = offered();
    hide(&app);

    let Some(title) = chosen_title(offer.as_ref(), record) else {
        return Ok(None);
    };
    crate::meeting_capture::meeting_start(app.clone(), Some(title))?;
    crate::tray::refresh_meeting_line(&app);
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
            w: 1280,
            h: 800,
        }
    }

    #[test]
    fn a_match_offers_a_prompt_and_starts_nothing() {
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
        assert_eq!(prompt.actions, ["Record".to_string(), "Not now".to_string()]);

        // Deciding is not starting: the recorder slot is exactly as it was, so
        // no microphone is open while the prompt is on screen.
        assert!(
            recorder.is_none(),
            "offering a prompt opens nothing; only Record does"
        );

        // And only Record is a decision to record: Not now chooses no title at
        // all, so the start path has nothing to start.
        assert_eq!(chosen_title(Some(&prompt), false), None);
        assert_eq!(
            chosen_title(Some(&prompt), true).as_deref(),
            Some(prompt.title.as_str())
        );
        assert_eq!(chosen_title(None, true), None, "no offer, nothing to start");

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
}
