//! Meeting detection: a pure decision over the window on screen.
//!
//! The shell already enumerates every window with its app name and title
//! (`capture::WindowMeta`), so "is a meeting on?" needs no event tap, no
//! network call and no per-meeting state — only a function of `(app, title)`
//! and the user's own rules. Built-in rules cover the three call apps the
//! companion line names; user rules are consulted first and win.

use crate::capture::WindowMeta;

/// One rule over a window's `(app, title)`.
///
/// Both fields are case-insensitive substrings; an empty field matches
/// anything. A rule with both fields empty matches nothing, so a blank row in
/// a settings list never turns every window into a meeting.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MeetingRule {
    pub app: String,
    pub title: String,
}

impl MeetingRule {
    pub fn new(app: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            app: app.into(),
            title: title.into(),
        }
    }

    /// Whether the rule matches a window. Empty fields are wildcards.
    pub fn matches(&self, app: &str, title: &str) -> bool {
        !self.is_empty() && contains(app, &self.app) && contains(title, &self.title)
    }

    pub fn is_empty(&self) -> bool {
        self.app.trim().is_empty() && self.title.trim().is_empty()
    }

    /// The rule in the words a surface shows: the fields the user filled in,
    /// joined, so a prompt can say *why* it asked. A blank rule has no words.
    pub fn label(&self) -> String {
        [self.app.trim(), self.title.trim()]
            .into_iter()
            .filter(|field| !field.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

/// Browsers run Google Meet, Zoom and Teams from a tab, where the app name is
/// the browser and only the title says which call app.
const BROWSERS: &[&str] = &[
    "Google Chrome",
    "Chromium",
    "Safari",
    "Firefox",
    "Microsoft Edge",
    "Brave Browser",
    "Arc",
    "Vivaldi",
];

/// Whether any window on screen is a meeting.
///
/// `user_rules` are checked before the built-in rules, so a rule the user
/// wrote is never overruled by the defaults.
pub fn meeting_active(windows: &[WindowMeta], user_rules: &[MeetingRule]) -> bool {
    windows
        .iter()
        .any(|w| window_is_a_meeting(&w.app, &w.title, user_rules))
}

/// The decision for one window: user rules first, then Google Meet, Zoom and
/// Teams.
pub fn window_is_a_meeting(app: &str, title: &str, user_rules: &[MeetingRule]) -> bool {
    matching_rule(app, title, user_rules).is_some()
}

/// The rule that made a window a meeting, in the words a surface shows — the
/// same decision as [`window_is_a_meeting`], carrying *which* rule answered so
/// a prompt can name it instead of asking about an anonymous match.
pub fn matching_rule(app: &str, title: &str, user_rules: &[MeetingRule]) -> Option<String> {
    if let Some(rule) = user_rules.iter().find(|rule| rule.matches(app, title)) {
        return Some(rule.label());
    }
    if default_rules_match(app, title) {
        return Some(default_rule_label(app, title));
    }
    None
}

/// The name of the call app the built-in rules recognised, for the prompt.
fn default_rule_label(app: &str, title: &str) -> String {
    if contains(app, "zoom.us") || contains(title, "Zoom Meeting") {
        return "Zoom".to_string();
    }
    if contains(app, "Microsoft Teams") || contains(app, "MSTeams") || contains(title, "teams.") {
        return "Microsoft Teams".to_string();
    }
    "Google Meet".to_string()
}

fn default_rules_match(app: &str, title: &str) -> bool {
    // The native clients say it in the app name, whatever the title.
    if contains(app, "zoom.us") || contains(app, "Microsoft Teams") || contains(app, "MSTeams") {
        return true;
    }
    // A browser tab: only the title names the call, and the title also carries
    // the browser's own suffix ("… - Google Chrome").
    is_browser(app)
        && (contains(title, "Meet - ")
            || contains(title, "meet.google.com")
            || contains(title, "Zoom Meeting")
            || contains(title, "teams.microsoft.com")
            || contains(title, "teams.live.com"))
}

fn is_browser(app: &str) -> bool {
    let app = app.trim();
    BROWSERS
        .iter()
        .any(|browser| browser.eq_ignore_ascii_case(app))
}

fn contains(haystack: &str, needle: &str) -> bool {
    let needle = needle.trim();
    needle.is_empty() || haystack.to_lowercase().contains(&needle.to_lowercase())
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
    fn meeting_candidates_match_the_default_rules() {
        // Google Meet in the browser the user is already in.
        assert!(window_is_a_meeting(
            "Google Chrome",
            "Meet - abc-defg-hij - Google Chrome",
            &[]
        ));
        assert!(window_is_a_meeting(
            "Safari",
            "meet.google.com/abc-defg-hij",
            &[]
        ));
        // Zoom's own client, and the browser tab it also opens.
        assert!(window_is_a_meeting("zoom.us", "Zoom Meeting", &[]));
        assert!(window_is_a_meeting(
            "Arc",
            "Weekly sync - Zoom Meeting",
            &[]
        ));
        // Teams, native client and browser tab.
        assert!(window_is_a_meeting(
            "Microsoft Teams",
            "Meeting in Design",
            &[]
        ));
        assert!(window_is_a_meeting(
            "Vivaldi",
            "teams.microsoft.com/l/meetup-join/…",
            &[]
        ));
        // The whole list is scanned, so it is enough that one window matches.
        let windows = [
            window("Notes", "Scratch"),
            window("Safari", "Meet - abc-defg-hij"),
        ];
        assert!(meeting_active(&windows, &[]));
    }

    #[test]
    fn windows_that_are_not_meetings_stay_quiet() {
        assert!(!window_is_a_meeting(
            "Notion",
            "Meet the team — onboarding",
            &[]
        ));
        assert!(!window_is_a_meeting("Notes", "Zoom Meeting notes", &[]));
        assert!(!window_is_a_meeting("Finder", "Documents", &[]));
        assert!(!meeting_active(&[], &[]));
    }

    #[test]
    fn user_rules_are_checked_before_the_defaults() {
        // A call app the defaults do not know: only the user's rule finds it.
        assert!(!window_is_a_meeting("Whereby", "Daily standup", &[]));
        let rules = [MeetingRule::new("Whereby", "")];
        assert!(window_is_a_meeting("Whereby", "Daily standup", &rules));
        // A blank rule matches nothing, so it cannot turn every window into a
        // meeting for the rest of the list.
        assert!(!window_is_a_meeting(
            "Finder",
            "Documents",
            &[MeetingRule::default()]
        ));
        // Precedence is order, not exclusion: the defaults still answer when
        // no user rule does.
        assert!(window_is_a_meeting("zoom.us", "Zoom Meeting", &rules));
    }
}
