//! The research question window (`docs/prd/start-a-research-job.md` R1,
//! RFC-0026 §4.2). An ordinary, focusable window opened from the tray; it is
//! not the non-activating result panel, so it can host a typed question.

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
}
