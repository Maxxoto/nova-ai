//! The guide an answer cites, and the one keystroke that opens it (R5 of
//! `docs/prd/coach-the-game.md`).
//!
//! A coach answer about a game is worth less than the walkthrough it is taken
//! from, and reaching that walkthrough is the alt-tab this product exists to
//! remove. So the answer's citation is read once, kept, and opened by a key the
//! person presses while the game still has focus.
//!
//! What keeps that from being an arbitrary "run what the model says" path is
//! [`GuideLink`]: it is the only type [`open_with`] accepts, and it can only be
//! built by [`GuideLink::parse`], which admits `http(s)` URLs with a host and
//! nothing else. A `file:` URL, a `javascript:` payload or a
//! `x-apple.systempreferences:` pane is not a guide, and never reaches a
//! browser through here — the answer text is model output, and model output is
//! not a command.
//!
//! Nothing in this module knows about a display: extraction, validation and the
//! remembered citation are pure values, and the process that opens the browser
//! is a closure the caller passes in, so a test proves the whole decision
//! without a browser opening.

use std::sync::Mutex;

/// The keystroke that opens the guide the current answer cites: one press, one
/// guide, on the same `Alt+Shift+<key>` family as the capture shortcuts so a
/// game's own bindings are left alone. A bare key cannot be taken from a game
/// — capturing it globally would eat an input the game needs.
pub const GUIDE_ACCELERATOR: &str = "Alt+Shift+G";

/// Characters that end a URL in prose: a sentence's full stop, a list
/// separator, and the brackets a citation is usually nested in. They are
/// stripped from the end only, never from the middle, so a query string
/// survives intact.
const TRAILING_PUNCTUATION: [char; 9] = ['.', ',', ';', ':', '!', ')', ']', '}', '\''];

/// A guide the answer cites: an `http(s)` URL, and nothing else.
///
/// The fields are private and the only constructor is [`GuideLink::parse`], so
/// a caller cannot build one from a string this module did not check — the
/// browser path is unreachable with an unvalidated URL by construction, not by
/// every caller remembering to check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuideLink {
    url: String,
}

impl GuideLink {
    /// Reads a candidate and keeps it only when it is a link the shell may hand
    /// to a browser: the scheme is `http` or `https`, the scheme is written
    /// with `://`, the host is non-empty, and the whole thing is free of
    /// whitespace and control characters.
    ///
    /// Surrounding whitespace is trimmed first, because a candidate is read out
    /// of a sentence.
    pub fn parse(candidate: &str) -> Option<Self> {
        let url = candidate.trim();
        if url.is_empty() {
            return None;
        }
        // A URL is one token: whitespace or a control character inside it is
        // either two things pasted together or an injection attempt.
        if url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control())
        {
            return None;
        }
        let rest = strip_scheme(url, "https://").or_else(|| strip_scheme(url, "http://"))?;
        // Everything up to the first path, query or fragment separator is the
        // authority; it has to name a host, so `https://` and `https:///x` are
        // not links to anywhere.
        let host = rest
            .split(['/', '?', '#'])
            .next()
            .unwrap_or_default();
        if host.is_empty() {
            return None;
        }
        // `user@host` is a guide page, `user:password@host` is a credential in a
        // URL, which nothing here has a reason to open.
        if host.contains('@') {
            return None;
        }
        Some(Self {
            url: url.to_string(),
        })
    }

    /// The URL as the answer wrote it — what the browser is opened with and
    /// what the HUD shows, so the person can read where the key will take them.
    pub fn url(&self) -> &str {
        &self.url
    }
}

/// `Some(rest)` when `url` starts with `scheme`, case-insensitively: `HTTP://`
/// is the same scheme as `http://`, and the URL is kept as written.
fn strip_scheme<'a>(url: &'a str, scheme: &str) -> Option<&'a str> {
    let head = url.get(..scheme.len())?;
    if !head.eq_ignore_ascii_case(scheme) {
        return None;
    }
    Some(&url[scheme.len()..])
}

/// The first guide URL in `answer`, if it cites one. The answer is prose, so
/// the URL is read out of it and its trailing punctuation dropped; a citation
/// is the first link, because that is the one the answer is pointing at.
pub fn cited(answer: &str) -> Option<GuideLink> {
    let start = find_url_start(answer)?;
    let rest = &answer[start..];
    let end = rest
        .find(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '"' | '<' | '>' | '`'))
        .unwrap_or(rest.len());
    let candidate = rest[..end].trim_end_matches(TRAILING_PUNCTUATION);
    GuideLink::parse(candidate)
}

/// The byte offset of the first `http://` or `https://` in `text`, matched
/// case-insensitively. Scanned by hand rather than with a regex so the crate
/// keeps no dependency for it, and over char boundaries so an answer with a
/// dash or an emoji in it cannot split a character.
fn find_url_start(text: &str) -> Option<usize> {
    text.char_indices().find_map(|(at, _)| {
        let rest = &text[at..];
        let https = rest
            .get(..8)
            .is_some_and(|head| head.eq_ignore_ascii_case("https://"));
        let http = rest
            .get(..7)
            .is_some_and(|head| head.eq_ignore_ascii_case("http://"));
        (https || http).then_some(at)
    })
}

/// The citation of the answer that is on screen right now. `Some` while the
/// current answer cites a guide; `None` when it cites nothing or no answer has
/// arrived, so the keystroke can never open a guide the answer on screen does
/// not name.
static CITED: Mutex<Option<GuideLink>> = Mutex::new(None);

fn cited_slot() -> std::sync::MutexGuard<'static, Option<GuideLink>> {
    // A poisoned lock still owns a usable slot; recover instead of panicking.
    CITED.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads the citation of a new answer and replaces the remembered one — with
/// the new guide, or with nothing when the new answer names none. Returns the
/// guide that is now openable, so the answer path can show it.
pub fn remember(answer: &str) -> Option<GuideLink> {
    let link = cited(answer);
    *cited_slot() = link.clone();
    link
}

/// The guide the current answer cites, if it cites one.
pub fn cited_now() -> Option<GuideLink> {
    cited_slot().clone()
}

/// Forgets the citation — what the stop control calls, so a stopped watch
/// leaves no key that opens a guide nobody asked about (R6).
pub fn clear() {
    *cited_slot() = None;
}

/// Opens `link` in the default browser through `spawn`, which is the caller's
/// path to the system: the shell passes [`open_in_browser`], a test passes a
/// recorder. Splitting the decision from the process is what makes "only
/// `http(s)` is openable" provable without a browser.
pub fn open_with<F>(link: &GuideLink, spawn: F) -> Result<(), String>
where
    F: FnOnce(&str) -> Result<(), String>,
{
    spawn(link.url())
}

/// Opens the guide `answer` cites, if it cites one. `None` means there was
/// nothing openable in the answer — no guide cited — as distinct from a guide
/// that was cited and failed to open (`Some(Err(_))`).
pub fn open_cited<F>(answer: &str, spawn: F) -> Option<Result<(), String>>
where
    F: FnOnce(&str) -> Result<(), String>,
{
    cited(answer).map(|link| open_with(&link, spawn))
}

/// Opens the remembered guide — the keystroke path. `None` when the answer on
/// screen cites no guide, which is the common case.
pub fn open_last<F>(spawn: F) -> Option<Result<(), String>>
where
    F: FnOnce(&str) -> Result<(), String>,
{
    cited_now().map(|link| open_with(&link, spawn))
}

/// The real opener: the system's handler for the scheme, handed the validated
/// URL. Only ever reached through [`GuideLink`], so the shell itself never
/// builds the argument.
pub fn open_in_browser(url: &str) -> Result<(), String> {
    std::process::Command::new("open")
        .arg(url)
        .spawn()
        .map(|_child| ())
        .map_err(|e| format!("could not open {url}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// The answer's cited guide is one keystroke away, and the keystroke can
    /// only ever hand the browser an `http(s)` URL: every other scheme a
    /// hostile answer could name is refused before anything is spawned.
    #[test]
    fn guide_link_opens_only_http_urls() {
        // A guide cited in a sentence: the full stop after it belongs to the
        // sentence, not to the URL.
        let sentence =
            "Hold the ledge then jump — see https://guides.example.com/vault-ledge.html for the timing.";
        let link = cited(sentence).expect("an http(s) URL in the answer is a guide");
        assert_eq!(link.url(), "https://guides.example.com/vault-ledge.html");

        // The citation a bracketed or quoted sentence carries is read out of
        // the prose just as cleanly, and a query string keeps its punctuation.
        assert_eq!(
            cited("(see http://example.com/walkthrough)").map(|l| l.url().to_string()),
            Some("http://example.com/walkthrough".to_string())
        );
        assert_eq!(
            cited("guide: \"https://example.com/watch?v=2&t=40s\", then go").map(|l| l.url().to_string()),
            Some("https://example.com/watch?v=2&t=40s".to_string())
        );
        // The scheme is matched case-insensitively and the URL is kept as
        // written; a link with no path is still a link.
        assert_eq!(
            cited("HTTPS://Example.COM").map(|l| l.url().to_string()),
            Some("HTTPS://Example.COM".to_string())
        );

        // Every scheme that is not http(s) is a guide the shell refuses — and
        // refusing it must not spawn anything at all.
        for hostile in [
            "open file:///etc/passwd for the config",
            "javascript:alert(1)",
            "see javascript://anything/x",
            "mailto:help@example.com",
            "x-apple.systempreferences:com.apple.preference.security?Privacy",
            "ftp://example.com/walkthrough",
            "data:text/html,<script>alert(1)</script>",
            "//example.com/no-scheme",
            "https://",
            "http:///no-host",
            "https://user:secret@example.com/guide",
        ] {
            assert!(
                cited(hostile).is_none(),
                "{hostile:?} must not be an openable guide"
            );
            let opened = RefCell::new(Vec::<String>::new());
            let outcome = open_cited(hostile, |url| {
                opened.borrow_mut().push(url.to_string());
                Ok(())
            });
            assert!(
                outcome.is_none(),
                "{hostile:?} must not produce an open attempt"
            );
            assert!(
                opened.borrow().is_empty(),
                "{hostile:?} reached the opener as {:?}",
                opened.borrow()
            );
        }

        // The opener's own argument check: whitespace or a control character
        // inside a candidate is refused even when a caller hands it in whole,
        // so the guard is not the sentence splitter's.
        for unopenable in [
            "https://example.com/a b",
            "https://example.com/a\u{7}",
            "  ",
        ] {
            assert!(
                GuideLink::parse(unopenable).is_none(),
                "{unopenable:?} must not parse as a guide"
            );
        }

        // The one that does open is spawned exactly once, with the URL the
        // answer wrote — no rewriting, no second attempt.
        let opened = RefCell::new(Vec::<String>::new());
        let outcome = open_cited("Try https://example.com/a.", |url| {
            opened.borrow_mut().push(url.to_string());
            Ok(())
        });
        assert_eq!(outcome, Some(Ok(())));
        assert_eq!(opened.borrow().as_slice(), ["https://example.com/a"]);

        // The keystroke opens what the answer on screen cites, and only that:
        // a new answer that cites nothing clears the last guide instead of
        // leaving a key that opens yesterday's page.
        clear();
        assert!(open_last(|_url| Ok(())).is_none(), "nothing cited yet");
        let remembered = remember(sentence).expect("the sentence cites a guide");
        assert_eq!(remembered.url(), "https://guides.example.com/vault-ledge.html");
        assert_eq!(cited_now().as_ref().map(GuideLink::url), Some(remembered.url()));
        let opened = RefCell::new(Vec::<String>::new());
        assert_eq!(
            open_last(|url| {
                opened.borrow_mut().push(url.to_string());
                Ok(())
            }),
            Some(Ok(()))
        );
        assert_eq!(
            opened.borrow().as_slice(),
            ["https://guides.example.com/vault-ledge.html"]
        );
        assert!(remember("No guide for that one.").is_none());
        assert!(cited_now().is_none(), "an answer with no guide clears the key");
        assert!(open_last(|_url| Ok(())).is_none());

        // The key is the shell's own single action and collides with nothing
        // else the app already takes from the system.
        assert_eq!(GUIDE_ACCELERATOR, "Alt+Shift+G");
        assert!(!crate::hotkeys::ptt_conflict(
            GUIDE_ACCELERATOR,
            &crate::hotkeys::ALL_ACCELERATORS
        ));
        assert_ne!(GUIDE_ACCELERATOR, crate::hotkeys::DISMISS_ACCELERATOR);
    }
}
