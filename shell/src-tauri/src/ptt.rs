//! Push-to-talk raw-event route (W2, macOS). The session event tap is active
//! so the configured chord can be consumed before the focused app sees it
//! (RFC-0002 §4.3; RFC-0023 §4.2).

use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread::JoinHandle;

use core_foundation::base::TCFType;
use core_foundation::runloop::CFRunLoop;
use core_foundation::string::CFString;
use core_graphics::event::{
    CallbackResult, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement,
    CGEventType, EventField,
};

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn CGEventTapEnable(tap: *mut std::os::raw::c_void, enable: bool);
}

#[derive(Debug, PartialEq, Eq)]
pub enum PttError {
    PermissionDenied,
    TapCreateFailed,
}

pub fn permission_granted() -> bool {
    unsafe { AXIsProcessTrusted() }
}

pub const DEFAULT_PTT_KEYCODE: i64 = 100;

/// Next PTT state for a key event; `None` when nothing changed (other key,
/// auto-repeat, or a repeat of the current direction). A press additionally
/// requires the configured modifiers to be held; a release never does, so
/// letting go of the modifiers first still ends the hold cleanly.
pub fn transition(
    pressed: bool,
    keycode: i64,
    down: bool,
    autorepeat: bool,
    target: i64,
    mods_held: bool,
) -> Option<bool> {
    if keycode != target || autorepeat || pressed == down {
        return None;
    }
    if down && !mods_held {
        return None;
    }
    Some(down)
}

/// A tap re-arm drops any hold whose key-up may have been lost while macOS had
/// the tap disabled, so the next chord press is not swallowed as a repeat.
pub fn rearm_transition(pressed: bool) -> Option<bool> {
    pressed.then_some(false)
}

/// Whether a key event belongs to the configured push-to-talk chord and must
/// be consumed before the focused app receives it. True for the target key's
/// press when its modifiers are held, its auto-repeat while a hold is active,
/// and its release after a hold started (even if the modifiers went first).
pub fn chord_event_consumed(
    keycode: i64,
    down: bool,
    autorepeat: bool,
    pressed: bool,
    target: i64,
    mods_held: bool,
) -> bool {
    if keycode != target {
        return false;
    }
    if autorepeat {
        return pressed;
    }
    if down {
        return mods_held;
    }
    pressed
}

/// macOS disables an active tap when the callback is slow (`TapDisabledByTimeout`)
/// or the user disables event taps (`TapDisabledByUserInput`). The callback
/// still receives the notice, so it must re-enable the tap; otherwise the
/// configured chord silently falls through to the focused app (QA #239).
fn is_tap_disabled_event(ty: CGEventType) -> bool {
    matches!(
        ty,
        CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput
    )
}

fn translate_mods(expected: u32) -> core_graphics::event::CGEventFlags {
    use crate::hotkeys::{MOD_ALT, MOD_CMD, MOD_CTRL, MOD_FN, MOD_SHIFT};
    use core_graphics::event::CGEventFlags as F;
    let mut flags = F::CGEventFlagNull;
    if expected & MOD_SHIFT != 0 {
        flags |= F::CGEventFlagShift;
    }
    if expected & MOD_ALT != 0 {
        flags |= F::CGEventFlagAlternate;
    }
    if expected & MOD_CTRL != 0 {
        flags |= F::CGEventFlagControl;
    }
    if expected & MOD_CMD != 0 {
        flags |= F::CGEventFlagCommand;
    }
    if expected & MOD_FN != 0 {
        flags |= F::CGEventFlagSecondaryFn;
    }
    flags
}

/// Listens for global key events of `target` and sends `true` on press,
/// `false` on release to `tx`. The listener thread runs until the process exits.
pub fn spawn_listener(
    target: i64,
    mods: u32,
    tx: Sender<bool>,
) -> Result<JoinHandle<()>, PttError> {
    if !permission_granted() {
        return Err(PttError::PermissionDenied);
    }
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), PttError>>();

    let handle = std::thread::spawn(move || {
        let pressed = Arc::new(AtomicBool::new(false));
        let cb_pressed = Arc::clone(&pressed);
        let tap_port: Arc<AtomicPtr<std::os::raw::c_void>> =
            Arc::new(AtomicPtr::new(std::ptr::null_mut()));
        let cb_tap = Arc::clone(&tap_port);
        let expected_mods = translate_mods(mods);
        let require_mods = mods != 0;
        let tap = CGEventTap::new(
            CGEventTapLocation::Session,
            CGEventTapPlacement::HeadInsertEventTap,
            CGEventTapOptions::Default,
            // KeyDown/KeyUp only: a mask bit for the TapDisabled* sentinels
            // shifts 1u64 by 0xFFFFFFFE/0xFFFFFFFF, which panics on overflow
            // in debug builds. macOS delivers those events to the callback
            // regardless of the mask, so the re-arm below still fires.
            vec![CGEventType::KeyDown, CGEventType::KeyUp],
            move |_proxy, ty, event| {
                if is_tap_disabled_event(ty) {
                    eprintln!("ruoxi: ptt tap {ty:?} — re-enabling");
                    let port = cb_tap.load(Ordering::Relaxed);
                    if !port.is_null() {
                        unsafe { CGEventTapEnable(port, true) };
                    }
                    let was_pressed = cb_pressed.swap(false, Ordering::Relaxed);
                    if let Some(next) = rearm_transition(was_pressed) {
                        let _ = tx.send(next);
                    }
                    return CallbackResult::Keep;
                }
                // Same boundary rule as the esc tap: a panic must not unwind
                // through the C trampoline (it aborts the app).
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let keycode =
                        event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE);
                    let autorepeat =
                        event.get_integer_value_field(EventField::KEYBOARD_EVENT_AUTOREPEAT) != 0;
                    let down = matches!(ty, CGEventType::KeyDown);
                    let flags = event.get_flags();
                    let mods_held = !require_mods || (flags & expected_mods) == expected_mods;
                    let prev = cb_pressed.load(Ordering::Relaxed);
                    if let Some(next) =
                        transition(prev, keycode, down, autorepeat, target, mods_held)
                    {
                        cb_pressed.store(next, Ordering::Relaxed);
                        let _ = tx.send(next);
                    }
                    if chord_event_consumed(keycode, down, autorepeat, prev, target, mods_held) {
                        CallbackResult::Drop
                    } else {
                        CallbackResult::Keep
                    }
                }));
                match outcome {
                    Ok(result) => result,
                    Err(panic) => {
                        eprintln!("ruoxi: ptt tap panicked: {panic:?}");
                        CallbackResult::Keep
                    }
                }
            },
        );
        let tap = match tap {
            Ok(t) => t,
            Err(()) => {
                // An active tap needs full Accessibility trust, not Input
                // Monitoring; without it push-to-talk is dead, so say why.
                eprintln!(
                    "ruoxi: ptt event tap creation failed — grant Accessibility to the launching app"
                );
                let _ = ready_tx.send(Err(PttError::TapCreateFailed));
                return;
            }
        };
        let source = match tap.mach_port().create_runloop_source(0) {
            Ok(s) => s,
            Err(()) => {
                eprintln!("ruoxi: ptt event tap run-loop source creation failed");
                let _ = ready_tx.send(Err(PttError::TapCreateFailed));
                return;
            }
        };
        // The source must attach to the default mode: common modes is an
        // empty set on a bare thread runloop and the tap never fires (S1).
        let mode = CFString::new("kCFRunLoopDefaultMode");
        let rl = CFRunLoop::get_current();
        rl.add_source(&source, mode.as_concrete_TypeRef());
        tap_port.store(
            tap.mach_port().as_concrete_TypeRef() as *mut std::os::raw::c_void,
            Ordering::Relaxed,
        );
        tap.enable();
        let _ = ready_tx.send(Ok(()));
        CFRunLoop::run_current();
    });

    match ready_rx.recv() {
        Ok(Ok(())) => Ok(handle),
        Ok(Err(e)) => Err(e),
        Err(_) => Err(PttError::TapCreateFailed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TARGET: i64 = 100;

    #[test]
    fn other_keys_are_ignored() {
        assert_eq!(transition(false, 99, true, false, TARGET, true), None);
        assert_eq!(transition(true, 99, false, false, TARGET, true), None);
    }

    #[test]
    fn chord_keystroke_is_consumed_before_the_target() {
        let v = 9;
        // Press with modifiers held is consumed and still starts the ask.
        assert!(chord_event_consumed(v, true, false, false, v, true));
        // Auto-repeat during a hold is consumed but leaves the state alone.
        assert!(chord_event_consumed(v, true, true, true, v, true));
        // Release is consumed even after the modifiers were let go first.
        assert!(chord_event_consumed(v, false, false, true, v, false));
        // Plain typing, unrelated chords and unmodified presses pass through.
        assert!(!chord_event_consumed(v, true, false, false, v, false));
        assert!(!chord_event_consumed(8, true, false, false, v, true));
        assert!(!chord_event_consumed(v, false, false, false, v, true));
        assert!(!chord_event_consumed(v, true, true, false, v, true));
    }

    #[test]
    fn rearming_a_disabled_tap_releases_a_stuck_hold() {
        assert_eq!(rearm_transition(true), Some(false));
        assert_eq!(rearm_transition(false), None);
        assert_eq!(transition(false, TARGET, true, false, TARGET, true), Some(true));
    }

    #[test]
    fn disabled_tap_events_are_recognised() {
        assert!(is_tap_disabled_event(CGEventType::TapDisabledByTimeout));
        assert!(is_tap_disabled_event(CGEventType::TapDisabledByUserInput));
        assert!(!is_tap_disabled_event(CGEventType::KeyDown));
        assert!(!is_tap_disabled_event(CGEventType::KeyUp));
    }

    #[test]
    fn autorepeat_is_ignored() {
        assert_eq!(transition(true, TARGET, true, true, TARGET, true), None);
    }

    #[test]
    fn press_requires_modifiers_when_configured() {
        assert_eq!(transition(false, TARGET, true, false, TARGET, true), Some(true));
        assert_eq!(transition(false, TARGET, true, false, TARGET, false), None);
    }

    #[test]
    fn release_works_even_without_modifiers() {
        assert_eq!(transition(true, TARGET, false, false, TARGET, false), Some(false));
    }

    #[test]
    fn duplicate_direction_is_ignored() {
        assert_eq!(transition(true, TARGET, true, false, TARGET, true), None);
        assert_eq!(transition(false, TARGET, false, false, TARGET, true), None);
    }

    #[test]
    fn modifier_bitmask_parses_from_accelerator() {
        use crate::hotkeys::{ptt_modifiers, MOD_ALT, MOD_CMD, MOD_CTRL, MOD_SHIFT};
        assert_eq!(ptt_modifiers("Alt+Shift+V"), MOD_ALT | MOD_SHIFT);
        assert_eq!(ptt_modifiers("Ctrl+Option+Space"), MOD_CTRL | MOD_ALT);
        assert_eq!(ptt_modifiers("Cmd+Shift+Space"), MOD_CMD | MOD_SHIFT);
        assert_eq!(ptt_modifiers("F8"), 0);
        assert_eq!(ptt_modifiers("V"), 0);
    }
}
