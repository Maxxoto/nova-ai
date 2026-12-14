//! The capture worker's body, as one gate every gesture passes through
//! (RFC-0017 §4.2, R2).
//!
//! R1 made a bitmap impossible without [`crate::capture::Admitted`]. This is the
//! second half: the worker that owns the three hotkeys and the three tray
//! capture items, lifted out of `lib.rs` so a refused gesture is a unit test
//! over a temporary store instead of nine manual presses. The three things a
//! gesture does — take the bitmap, publish the stored record, say why it could
//! not — are [`Seams`] rather than calls, so the test observes each one and the
//! worker cannot take a picture, raise a panel or stay silent behind the test's
//! back.
//!
//! A paused gesture leaves the store untouched: no row, no PNG, no index entry,
//! and no `panel:capture` event, because [`handle_intent`] refuses before
//! `take` and `publish` are reachable. It raises exactly one note, in the
//! switch's own words, and that note is the only thing it writes.

use crate::capture::{Admitted, CaptureError, CaptureRefusal, Captured, PAUSED_WORDS};
use crate::capture_store::{CaptureRecord, CaptureStore, InsertOutcome, Trimmed};
use crate::hotkeys::CaptureIntent;
use crate::settings::Settings;

/// What one gesture took. The region drag is its own case: the overlay window
/// opens and the frame arrives later at its commit, which R1 gates separately.
#[derive(Debug)]
pub enum Taken {
    /// A bitmap this gesture produced, ready to store.
    Captured(Captured),
    /// The region overlay opened; nothing is stored until its commit.
    OverlayOpened,
    /// The person cancelled the gesture (the system picker's Esc).
    Cancelled,
    /// The gesture was admitted and failed on its own terms.
    Failed(CaptureError),
}

impl Taken {
    /// Folds a producer's own result into the seam's answer, so the worker's
    /// intent match stays one expression per producer.
    pub fn from_result(result: Result<Captured, CaptureError>) -> Self {
        match result {
            Ok(captured) => Taken::Captured(captured),
            Err(CaptureError::Cancelled) => Taken::Cancelled,
            Err(e) => Taken::Failed(e),
        }
    }
}

/// What one gesture did. The caller turns this into the tray's line and the
/// panel's raise; a [`GestureOutcome::Refused`] has no record to name, which is
/// what makes "no `panel:capture` event" structural rather than remembered.
#[derive(Debug)]
pub enum GestureOutcome {
    Stored {
        record: CaptureRecord,
        /// Whether the store gained this capture (an exact duplicate does not).
        created: bool,
        /// What the insert's trim removed, for the tray's last-trim line.
        trimmed: Trimmed,
        /// The capture's screen origin, for the panel's placement.
        origin: (f64, f64),
    },
    OverlayOpened,
    Cancelled,
    /// The gesture was admitted and failed; the string is the tray's line.
    Failed(String),
    /// The switch refused the gesture before any bitmap existed.
    Refused(CaptureRefusal),
}

impl GestureOutcome {
    /// The record this gesture published, if it published one.
    pub fn stored(&self) -> Option<&CaptureRecord> {
        match self {
            Self::Stored { record, .. } => Some(record),
            _ => None,
        }
    }
}

/// The three things a gesture needs from the shell. They are values rather than
/// calls so [`handle_intent`] is the worker's whole body and a test can run it
/// over a temporary store with no window server, no panel and no tray.
pub struct Seams<'a> {
    /// Takes the bitmap for an admitted gesture. A refused gesture never
    /// reaches this, which is how "no PNG while paused" is enforced rather than
    /// remembered.
    pub take: &'a dyn Fn(&Admitted, CaptureIntent) -> Taken,
    /// Publishes a stored record: the panel's context row, its raise and the
    /// `panel:capture` event, in the order the worker always did them.
    pub publish: &'a dyn Fn(&CaptureRecord, (f64, f64)),
    /// Says the refusal on screen, once per refused gesture.
    pub note: &'a dyn Fn(CaptureRefusal),
}

/// One gesture: read the switch at the gesture, refuse before any bitmap
/// exists, or take and store it.
///
/// The switch is read here and nowhere else on this path. The retention policy
/// is set only for an admitted gesture: a paused one touches nothing, not even
/// the store's in-memory policy.
pub fn handle_intent(
    store: &CaptureStore,
    settings: &Settings,
    intent: CaptureIntent,
    seams: &Seams<'_>,
) -> GestureOutcome {
    let admitted = match crate::capture::admit(settings) {
        Ok(admitted) => admitted,
        Err(refusal) => {
            // The one note, in the switch's own words. `PAUSED_WORDS` is the
            // single spelling; this line does not invent a second sentence.
            debug_assert_eq!(refusal.words(), PAUSED_WORDS);
            (seams.note)(refusal);
            return GestureOutcome::Refused(refusal);
        }
    };

    store.set_policy(settings.retention_policy());
    match (seams.take)(&admitted, intent) {
        Taken::Captured(cap) => {
            // Read before the capture is consumed: the store schema has no x/y,
            // so the origin travels beside the record instead.
            let origin = (cap.origin_x, cap.origin_y);
            match store.insert(&crate::capture::to_new_capture(cap)) {
                Ok(InsertOutcome {
                    record,
                    created,
                    trimmed,
                }) => {
                    (seams.publish)(&record, origin);
                    GestureOutcome::Stored {
                        record,
                        created,
                        trimmed,
                        origin,
                    }
                }
                Err(e) => GestureOutcome::Failed(format!("capture store error: {e}")),
            }
        }
        Taken::OverlayOpened => GestureOutcome::OverlayOpened,
        Taken::Cancelled => GestureOutcome::Cancelled,
        Taken::Failed(e) => GestureOutcome::Failed(format!("capture failed: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture_store::TimelineFilter;
    use crate::capture_store::Scope;
    use std::cell::{Cell, RefCell};

    fn captured() -> Captured {
        Captured {
            scope: Scope::Window,
            // The store never parses the image; it hashes and writes the bytes.
            png: b"a gate test's pretend png".to_vec(),
            w_px: 40,
            h_px: 30,
            scale: 2.0,
            app: Some("Preview".to_string()),
            title: Some("a window".to_string()),
            display_id: Some(1),
            origin_x: 120.0,
            origin_y: 240.0,
            selection: None,
            target_pid: Some(4242),
        }
    }

    fn all_rows(store: &CaptureStore) -> Vec<CaptureRecord> {
        store
            .timeline(&TimelineFilter {
                limit: 100,
                ..Default::default()
            })
            .expect("timeline")
    }

    fn images_on_disk(root: &std::path::Path) -> usize {
        // The store files a capture under captures/<yyyy>/<mm>/<dd>/, so the
        // count walks the tree rather than one directory.
        fn walk(dir: &std::path::Path, found: &mut usize) {
            for entry in std::fs::read_dir(dir).expect("captures dir").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, found);
                } else if path.extension().is_some_and(|ext| ext == "png") {
                    *found += 1;
                }
            }
        }
        let mut found = 0;
        walk(&root.join("captures"), &mut found);
        found
    }

    #[test]
    fn a_paused_gesture_writes_nothing_and_says_so() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = CaptureStore::open(dir.path()).expect("open");
        let mut settings = Settings::default();
        settings.pause_captures = true;

        // The seams count what a gesture does, because "nothing" is only
        // provable by observing every door it could have gone through.
        let takes = Cell::new(0u32);
        let publishes = Cell::new(0u32);
        let notes: RefCell<Vec<&'static str>> = RefCell::new(Vec::new());
        let seams = Seams {
            take: &|_: &Admitted, _: CaptureIntent| {
                takes.set(takes.get() + 1);
                Taken::Captured(captured())
            },
            publish: &|_: &CaptureRecord, _: (f64, f64)| {
                publishes.set(publishes.get() + 1);
            },
            note: &|refusal: CaptureRefusal| notes.borrow_mut().push(refusal.words()),
        };

        // The three capture hotkeys and the three tray capture items are these
        // three intents; a region drag is `Region`, refused here before the
        // overlay window a person would drag in is ever built.
        for intent in [
            CaptureIntent::Fullscreen,
            CaptureIntent::Window,
            CaptureIntent::Region,
        ] {
            let outcome = handle_intent(&store, &settings, intent.clone(), &seams);
            assert!(
                matches!(outcome, GestureOutcome::Refused(CaptureRefusal::Paused)),
                "{intent:?} was not refused: {outcome:?}"
            );
        }

        // No bitmap was taken and nothing was published: no panel raise, no
        // `panel:capture` event.
        assert_eq!(takes.get(), 0, "a paused gesture reached the bitmap");
        assert_eq!(publishes.get(), 0, "a paused gesture published a capture");

        // Exactly one note per refused gesture, in the switch's own words.
        let said = notes.borrow();
        assert_eq!(said.len(), 3, "one note per refusal, got {said:?}");
        assert!(
            said.iter().all(|words| *words == PAUSED_WORDS),
            "the note must use the switch's words: {said:?}"
        );

        // The store is untouched: no row, no PNG, no index entry.
        assert!(
            all_rows(&store).is_empty(),
            "a paused gesture wrote a capture row"
        );
        assert_eq!(
            images_on_disk(dir.path()),
            0,
            "a paused gesture wrote an image file"
        );

        // The gate does not leak into the running case: with the switch off the
        // same gesture takes, publishes and stores exactly as it did before.
        settings.pause_captures = false;
        let outcome = handle_intent(&store, &settings, CaptureIntent::Window, &seams);
        match outcome {
            GestureOutcome::Stored {
                record,
                created,
                origin,
                ..
            } => {
                assert!(created);
                assert_eq!(origin, (120.0, 240.0), "the origin travels with the record");
                assert_eq!(record.target_pid, Some(4242));
            }
            other => panic!("an unpaused gesture was not stored: {other:?}"),
        }
        assert_eq!(takes.get(), 1, "the bitmap was taken once");
        assert_eq!(publishes.get(), 1, "the record was published once");
        assert_eq!(
            notes.borrow().len(),
            3,
            "an admitted gesture is not a refusal"
        );
        assert_eq!(all_rows(&store).len(), 1);
        assert_eq!(images_on_disk(dir.path()), 1);
    }

    /// RFC-0017 R3: the refusal note is one line above every window in the
    /// switch's words, joins a full-screen app's Space, never takes the
    /// keyboard, re-uses one window rather than stacking a second note, and
    /// disappears without a click.
    #[test]
    fn one_note_never_takes_the_keyboard() {
        use crate::capture_note::{LABEL, NOTE_H, VISIBLE_FOR, WINDOW};
        use crate::meeting_notice::{NoticeWindow, INDICATOR_LABEL, PROMPT_LABEL};

        // One window, keyed by its own label, distinct from the panel and the
        // meeting surfaces so a refused gesture never stacks on or steals theirs.
        assert_eq!(WINDOW.label, LABEL);
        assert_eq!(
            WINDOW,
            NoticeWindow {
                label: "capture-paused-note",
                always_on_top: true,
                joins_fullscreen_spaces: true,
                takes_focus: false,
            }
        );
        assert_ne!(WINDOW.label, PROMPT_LABEL);
        assert_ne!(WINDOW.label, INDICATOR_LABEL);
        assert_ne!(WINDOW.label, crate::panel::PANEL_LABEL);

        // Above every window, on a full-screen app's Space, one line, and
        // never the keyboard.
        assert!(WINDOW.always_on_top, "the note is above ordinary windows");
        assert!(
            WINDOW.joins_fullscreen_spaces,
            "the note is raised onto a full-screen Space"
        );
        assert!(!WINDOW.takes_focus, "the note is read, never typed into");
        assert!(NOTE_H <= 48.0, "the note is one line, not a card: {NOTE_H}px");

        // The switch's own words, identical wherever the refusal is shown.
        assert_eq!(
            crate::capture::CaptureRefusal::Paused.words(),
            PAUSED_WORDS
        );
        assert_eq!(
            crate::meeting_notice::NoticeHold::CapturesPaused.reason(),
            PAUSED_WORDS
        );

        // It leaves on its own without a click: the auto-dismiss timer is
        // armed on both the reuse and the first-build paths.
        assert!(!VISIBLE_FOR.is_zero(), "the note dismisses on its own");

        // The builder must make the window unfocusable, not merely unfocused
        // at creation, and a repeated refusal must bring the one window back
        // without `Window::show` — on macOS that calls
        // `make_key_and_order_front_sync` and takes the keyboard from the app
        // whose shortcut was refused.
        let source = include_str!("capture_note.rs");
        let production = &source[..source.find("#[cfg(test)]").unwrap_or(source.len())];
        assert!(
            production.contains(".focused(WINDOW.takes_focus)")
                && production.contains(".focusable(WINDOW.takes_focus)"),
            "the note must be built unfocusable, not merely unfocused at creation"
        );
        assert!(
            !production.contains(".show()"),
            "re-using the note must not call Window::show, which keys the window"
        );
        assert!(
            production.contains("get_webview_window(LABEL)"),
            "a repeated refusal re-uses the labelled note window"
        );
        assert!(
            production.matches("arm_dismiss(app.clone())").count() >= 2,
            "both the reuse and first-build paths arm the click-free dismissal"
        );
    }
}
