//! The research question window (`docs/prd/start-a-research-job.md` R1,
//! RFC-0026 §4.2). An ordinary, focusable window opened from the tray; it is
//! not the non-activating result panel, so it can host a typed question.

use serde_json::json;

use crate::brain::BrainLink;

pub const WINDOW_LABEL: &str = "research";
pub const MENU_ID: &str = "research";
pub const MENU_LABEL: &str = "Research…";
pub const WINDOW_TITLE: &str = "Ruoxi — Research";
pub const QUESTION_VIEW: &str = "index.html?view=research";

/// The one tray row that opens the research question window.
pub fn menu_entry() -> (&'static str, &'static str) {
    (MENU_ID, MENU_LABEL)
}

/// Opens the research question window, focusing the existing one if it is
/// already up. Like Settings and Timeline it is decorated and may take focus —
/// unlike the result panel it hosts a typed field.
pub fn show(app: &tauri::AppHandle) {
    use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

    if let Some(win) = app.get_webview_window(WINDOW_LABEL) {
        let _ = win.show();
        let _ = win.set_focus();
        return;
    }

    let built = WebviewWindowBuilder::new(
        app,
        WINDOW_LABEL,
        WebviewUrl::App(QUESTION_VIEW.into()),
    )
    .title(WINDOW_TITLE)
    .inner_size(560.0, 240.0)
    .resizable(true)
    .decorations(true)
    .always_on_top(false)
    .transparent(false)
    .center()
    .build();

    if let Err(e) = built {
        eprintln!("ruoxi: research window build failed: {e}");
    }
}

/// Hides the question window if it is open, leaving the result panel alone.
pub fn hide(app: &tauri::AppHandle) {
    use tauri::Manager;

    if let Some(win) = app.get_webview_window(WINDOW_LABEL) {
        let _ = win.hide();
    }
}

/// One shell effect applied after the sidecar accepts a research job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartEffect {
    HideQuestionWindow,
    ShowPanel,
}

/// Refuses a second job while one is already streaming, before the brain is
/// touched (`docs/prd/start-a-research-job.md` R2).
fn ensure_no_active_research(active: bool) -> Result<(), String> {
    if active {
        return Err("a research job is already running".to_string());
    }
    Ok(())
}

/// Trims and validates the question, forwards `research.start`, and returns
/// the ordered shell effects for an accepted job. Empty or offline input is
/// refused without returning any effect, so the window stays open.
pub fn start_effects(question: &str, brain: &BrainLink) -> Result<Vec<StartEffect>, String> {
    let trimmed = question.trim();
    if trimmed.is_empty() {
        return Err("a research job needs a question".to_string());
    }
    brain.send("research.start", json!({ "question": trimmed }))?;
    Ok(vec![StartEffect::HideQuestionWindow, StartEffect::ShowPanel])
}

/// Applies the question-window start path: refuses a running job first, then
/// queues the trimmed question and only on success hides the question window
/// and shows the result panel so progress streams visibly.
pub fn apply_start(
    app: &tauri::AppHandle,
    brain: &BrainLink,
    question: &str,
) -> Result<(), String> {
    ensure_no_active_research(crate::supervisor::research_is_active())?;
    let effects = start_effects(question, brain)?;
    for effect in effects {
        match effect {
            StartEffect::HideQuestionWindow => hide(app),
            StartEffect::ShowPanel => crate::panel::show(app),
        }
    }
    Ok(())
}

#[tauri::command]
pub fn show_research(app: tauri::AppHandle) {
    show(&app);
}

#[tauri::command]
pub fn hide_research(app: tauri::AppHandle) {
    hide(&app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tray_offers_a_research_entry_point() {
        // R1: the tray installs exactly one Research… row whose id opens the
        // ordinary ?view=research question window, not the result panel.
        assert_eq!(menu_entry(), ("research", "Research…"));
        assert_eq!(WINDOW_LABEL, "research");
        assert_eq!(QUESTION_VIEW, "index.html?view=research");
        assert_eq!(WINDOW_TITLE, "Ruoxi — Research");

        let tray = include_str!("tray.rs");
        assert!(
            tray.contains("crate::research::menu_entry()"),
            "the tray installs the research row through menu_entry()"
        );
        assert!(
            tray.contains("crate::research::MENU_ID => crate::research::show(app)"),
            "clicking the research row opens the question window"
        );

        let source = include_str!("research.rs");
        assert!(
            source.contains("app.get_webview_window(WINDOW_LABEL)")
                && source.contains("win.set_focus()"),
            "an already-open research window is focused instead of duplicated"
        );
        assert!(
            source.contains(".decorations(true)")
                && source.contains(".always_on_top(false)"),
            "the question window is ordinary and focusable, not a floating panel"
        );
    }

    #[test]
    fn starting_research_hides_the_question_window_and_shows_the_panel() {
        // R2: blank and offline questions are refused without effects; an
        // accepted question is trimmed, sent as research.start, and then the
        // question window hides and the result panel shows.
        let link = BrainLink::new();
        let mut requests = link.take_receiver().expect("request queue");

        for blank in ["", "   ", "\n\t "] {
            assert_eq!(
                start_effects(blank, &link),
                Err("a research job needs a question".to_string()),
                "whitespace-only input must not queue a research job"
            );
        }
        assert!(
            requests.try_recv().is_err(),
            "a blank question sends nothing to the brain"
        );

        assert_eq!(
            start_effects("what changed?", &link),
            Err("brain offline".to_string()),
            "offline brain refuses with its own sentence and no effects"
        );
        assert!(requests.try_recv().is_err());

        link.set_online(true);
        assert_eq!(
            start_effects("  what changed?  ", &link),
            Ok(vec![StartEffect::HideQuestionWindow, StartEffect::ShowPanel]),
            "an accepted question returns hide-then-show effects in order"
        );
        let sent = requests.try_recv().expect("research.start queued");
        assert_eq!(sent.method, "research.start");
        assert_eq!(sent.params, json!({ "question": "what changed?" }));
        assert!(requests.try_recv().is_err(), "exactly one request queued");

        assert_eq!(
            ensure_no_active_research(true),
            Err("a research job is already running".to_string()),
            "a streaming job refuses a second question without touching the brain"
        );
        assert_eq!(ensure_no_active_research(false), Ok(()));

        let source = include_str!("research.rs");
        assert!(
            source.contains("ensure_no_active_research(crate::supervisor::research_is_active())?")
                && source.contains("let effects = start_effects(question, brain)?;")
                && source.contains("StartEffect::HideQuestionWindow => hide(app)")
                && source.contains("StartEffect::ShowPanel => crate::panel::show(app)"),
            "apply_start refuses active jobs first, then applies hide before show on success"
        );
        let brain = include_str!("brain.rs");
        assert!(
            brain.contains("crate::research::apply_start(&app, &brain, &question)"),
            "research_start delegates to the shared start path"
        );
        let lib = include_str!("lib.rs");
        assert!(
            lib.contains("research::show_research")
                && lib.contains("research::hide_research"),
            "the question window commands are registered beside research_start"
        );
    }
}
