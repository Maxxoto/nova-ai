//! The one line a refused capture gesture raises (RFC-0017 §4.2, R2).
//!
//! `DESIGN.md:282-283` names the shape: a *one-line dimmed overlay note* instead
//! of a hotkey that silently does nothing. The window rules are the meeting
//! pill's ([`crate::meeting_notice::NoticeWindow`]) — above every window, on a
//! full-screen app's Space, never the keyboard — and the label is the
//! de-duplication key, so five refused presses read as one note whose clock
//! restarts rather than five notes stacked on top of each other.
//!
//! The words come from [`crate::capture::CaptureRefusal::words`]: this module
//! draws the switch's sentence, it does not own a second spelling of it.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use crate::capture::CaptureRefusal;
use crate::meeting_notice::NoticeWindow;

/// The window's label — one window, never two notes.
pub const LABEL: &str = "capture-paused-note";

/// How the note is built, as values rather than calls buried in the builder,
/// so a test can pin what "above every window, never the keyboard" means to
/// AppKit. The label is what makes the window single: Tauri keys windows by it.
pub const WINDOW: NoticeWindow = NoticeWindow {
    label: LABEL,
    always_on_top: true,
    joins_fullscreen_spaces: true,
    // The note reports; it is read, not answered. Taking the keyboard would
    // steal the person's place in the app the refused shortcut interrupted.
    takes_focus: false,
};

/// One line, sized to it: wide enough for the switch's words at the panel's
/// body size, one row tall with its shadow room.
pub const NOTE_W: f64 = 260.0;
pub const NOTE_H: f64 = 44.0;

/// How long the note stays. Long enough to read one line twice, short enough
/// that it is gone before the person switches back to the window they paused
/// for — and it disappears without a click.
pub const VISIBLE_FOR: Duration = Duration::from_millis(2600);

/// What the note says, in the shape both the event and the state command carry.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct NoteState {
    pub words: String,
}

static NOTE: Mutex<Option<NoteState>> = Mutex::new(None);
/// The newest note's generation. A repeat refusal bumps it, so the older
/// timer's wake-up finds itself stale and leaves the newer note alone.
static GENERATION: AtomicU64 = AtomicU64::new(0);

fn slot() -> std::sync::MutexGuard<'static, Option<NoteState>> {
    // A poisoned lock still owns a usable slot; recover instead of panic.
    NOTE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The note currently on screen, if any — written before the window is built so
/// the view's first paint finds the words the refusal already spoke.
pub fn current() -> Option<NoteState> {
    slot().clone()
}

/// Raises the note for one refused gesture: the switch's words, above every
/// window, one window re-used, gone in [`VISIBLE_FOR`] without a click. The
/// whole raise hops to the main thread so the slot write, the generation bump
/// and the queued hide can never interleave on different threads.
pub fn show(app: &tauri::AppHandle, refusal: CaptureRefusal) {
    let runner = app.clone();
    let _ = app.run_on_main_thread(move || show_on_main(&runner, refusal));
}

fn show_on_main(app: &tauri::AppHandle, refusal: CaptureRefusal) {
    use tauri::{Emitter, Manager};

    let state = NoteState {
        words: refusal.words().to_string(),
    };
    {
        let mut slot = slot();
        *slot = Some(state.clone());
    }
    // A window already built gets the new words through its own event; the
    // state above is the first paint's route and the two always agree.
    let _ = app.emit_to(LABEL, "capture:note", &state);

    if let Some(win) = app.get_webview_window(LABEL) {
        // Re-use the one window. Not Tauri's Window::show: on macOS it calls
        // `make_key_and_order_front_sync`, which makes the note key and steals
        // the keyboard from the app whose shortcut was refused. The panel's
        // raise uses `orderFrontRegardless`, which puts it back above every
        // window and on the full-screen Space without touching focus.
        if WINDOW.joins_fullscreen_spaces {
            crate::panel::raise_above_fullscreen(app, &win, LABEL, Some((NOTE_W, NOTE_H)));
        }
        arm_dismiss(app.clone());
        return;
    }

    let built = tauri::WebviewWindowBuilder::new(
        app,
        WINDOW.label,
        tauri::WebviewUrl::App("index.html?view=capture-note".into()),
    )
    .title("Ruoxi — captures paused")
    .inner_size(NOTE_W, NOTE_H)
    .resizable(false)
    .decorations(false)
    .transparent(true)
    .always_on_top(WINDOW.always_on_top)
    .skip_taskbar(true)
    .shadow(false)
    // The note is read, never typed into: it must not take the keyboard from
    // the app whose shortcut it refused. `focusable` keeps a later re-show or
    // click from making it key; `focused` keeps the first paint from doing so.
    .focused(WINDOW.takes_focus)
    .focusable(WINDOW.takes_focus)
    .accept_first_mouse(true)
    .visible(true)
    .build();

    match built {
        Ok(win) => {
            if WINDOW.joins_fullscreen_spaces {
                crate::panel::raise_above_fullscreen(app, &win, LABEL, Some((NOTE_W, NOTE_H)));
            }
            arm_dismiss(app.clone());
        }
        Err(e) => {
            // No window: the words are still in the slot and the tray glyph
            // says the same state. Report it rather than refusing silently.
            eprintln!("ruoxi: capture pause note window failed: {e}");
        }
    }
}

/// Takes the note off the screen. The window is hidden, not destroyed: the next
/// refused gesture re-uses it.
pub fn hide(app: &tauri::AppHandle) {
    use tauri::Manager;

    slot().take();
    if let Some(win) = app.get_webview_window(LABEL) {
        let _ = win.hide();
    }
}

/// Whether the timer armed for `generation` is still the newest note.
fn is_current(generation: u64) -> bool {
    GENERATION.load(Ordering::SeqCst) == generation
}

/// Hides only when `generation` has not been superseded, so a stale timer's
/// queued main-thread hop cannot kill a newer refusal's note.
fn hide_if_current(generation: u64, dismiss: impl FnOnce()) {
    if is_current(generation) {
        dismiss();
    }
}

/// Schedules the note's own disappearance. One timer per note, not per window:
/// a repeat refusal bumps [`GENERATION`] so the earlier timer expires without
/// hiding the words the newer gesture just raised. The generation is checked
/// again inside the main-thread closure: a refusal arriving between the timer's
/// wake-up and the queued hop must not have its note hidden by the older timer.
fn arm_dismiss(app: tauri::AppHandle) {
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        std::thread::sleep(VISIBLE_FOR);
        if !is_current(generation) {
            return;
        }
        let runner = app.clone();
        let _ = app.run_on_main_thread(move || {
            hide_if_current(generation, || hide(&runner));
        });
    });
}

/// What the note's view reads on its first paint: the words the refusal wrote
/// before the window existed. A later refusal reaches the built window as the
/// `capture:note` event instead.
#[tauri::command]
pub fn capture_note_state() -> Option<NoteState> {
    current()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A repeat refusal between the timer's wake-up and its queued main-thread
    /// hide must survive: the closure re-checks the generation it was armed for.
    #[test]
    fn a_stale_timer_never_hides_the_newer_note() {
        let stale = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
        let newer = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
        let mut hidden = false;
        hide_if_current(stale, || hidden = true);
        assert!(
            !hidden,
            "a superseded timer must not hide the newer refusal's note"
        );
        hide_if_current(newer, || hidden = true);
        assert!(hidden, "the newest timer still hides its own note");
    }
}
