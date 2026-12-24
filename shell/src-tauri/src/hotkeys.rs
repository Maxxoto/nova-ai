//! Capture hotkeys (W2): accelerators → capture intents. Registration happens
//! via tauri-plugin-global-shortcut in `lib::run`.
//!
//! Also owns the rebindable push-to-talk helpers: [`ptt_keycode`] maps an
//! accelerator to the macOS virtual keycode the `ptt` event tap matches, and
//! [`ptt_conflict`] / [`validate_ptt_hotkey`] reject capture-shortcut clashes.
//! All pure and unit-tested; [`validate_hotkey`] is the thin command wrapper.

use std::collections::BTreeSet;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptureIntent {
    Region,
    Window,
    Fullscreen,
}

fn capture_slot_label(intent: CaptureIntent) -> &'static str {
    match intent {
        CaptureIntent::Region => "region",
        CaptureIntent::Window => "window",
        CaptureIntent::Fullscreen => "full screen",
    }
}

pub const ALL_ACCELERATORS: [&str; 3] = ["Alt+Shift+R", "Alt+Shift+W", "Alt+Shift+F"];

/// Dismisses the result panel. Esc is deliberately not this: Esc stops the
/// read-aloud instead, so it can never leave the panel unshown.
pub const DISMISS_ACCELERATOR: &str = "Alt+Shift+D";

/// The dismiss accelerator the shell registered at startup. Settings says a
/// rebind applies on the next start, so the surfaces advertise the key that is
/// live now rather than a saved value that does not work until a restart.
static ACTIVE_DISMISS_HOTKEY: OnceLock<String> = OnceLock::new();

/// Records the accelerator `lib::run` registered for the dismiss and
/// meeting-stop shortcut. The first registration wins for the process.
pub fn set_active_dismiss_hotkey(accel: &str) {
    let _ = ACTIVE_DISMISS_HOTKEY.set(accel.to_string());
}

/// The shortcut the shell actually registered this session, falling back to
/// the built-in default when no startup registration has recorded one.
pub fn active_dismiss_hotkey() -> String {
    ACTIVE_DISMISS_HOTKEY
        .get()
        .cloned()
        .unwrap_or_else(|| DISMISS_ACCELERATOR.to_string())
}

pub fn accelerator(intent: CaptureIntent) -> &'static str {
    match intent {
        CaptureIntent::Region => ALL_ACCELERATORS[0],
        CaptureIntent::Window => ALL_ACCELERATORS[1],
        CaptureIntent::Fullscreen => ALL_ACCELERATORS[2],
    }
}

/// The one accelerator normalization shared by intent matching, conflict
/// detection and keycode lookup: lowercase, split on `+`, `option` aliases to
/// `alt`, and a leading `key` (DOM `KeyboardEvent.code` style) is stripped.
/// Order and duplicates are discarded.
fn accelerator_tokens(shortcut: &str) -> BTreeSet<String> {
    shortcut
        .to_lowercase()
        .split('+')
        .map(|t| match t.trim() {
            "option" => "alt".to_string(),
            other => other.trim_start_matches("key").to_string(),
        })
        .collect()
}

pub fn intent_from_accelerator(shortcut: &str) -> Option<CaptureIntent> {
    let tokens = accelerator_tokens(shortcut);
    if !tokens.contains("alt") || !tokens.contains("shift") {
        return None;
    }
    if tokens.contains("r") {
        Some(CaptureIntent::Region)
    } else if tokens.contains("w") {
        Some(CaptureIntent::Window)
    } else if tokens.contains("f") {
        Some(CaptureIntent::Fullscreen)
    } else {
        None
    }
}

/// The three capture accelerators saved in settings, in slot order
/// Region → Window → Fullscreen, paired with the intent each fires.
pub fn configured_capture_accelerators(
    settings: &crate::settings::Settings,
) -> [(CaptureIntent, String); 3] {
    [
        (
            CaptureIntent::Region,
            settings.capture_region_hotkey.clone(),
        ),
        (
            CaptureIntent::Window,
            settings.capture_window_hotkey.clone(),
        ),
        (
            CaptureIntent::Fullscreen,
            settings.capture_fullscreen_hotkey.clone(),
        ),
    ]
}

/// Maps a shortcut delivered by the global-shortcut plugin back to the capture
/// slot configured for it under the shared accelerator normalization, so a
/// rebound chord fires its own gesture instead of matching r/w/f letters.
pub fn intent_for_configured_accelerator(
    shortcut: &str,
    configured: &[(CaptureIntent, String)],
) -> Option<CaptureIntent> {
    let tokens = accelerator_tokens(shortcut);
    configured
        .iter()
        .find(|(_, accel)| accelerator_tokens(accel) == tokens)
        .map(|(intent, _)| *intent)
}

/// Attempts every configured capture accelerator once through `register`.
/// A refused chord is reported in the returned `(accelerator, error)` list and
/// logged, and the remaining slots are still attempted so one key owned by
/// another app cannot take the other two capture gestures down at startup.
pub fn register_capture_accelerators(
    configured: &[(CaptureIntent, String)],
    mut register: impl FnMut(&str) -> Result<(), String>,
) -> Vec<(String, String)> {
    let mut refused = Vec::new();
    for (_, accel) in configured {
        if let Err(e) = register(accel) {
            eprintln!("ruoxi: capture hotkey {accel:?} register failed: {e}");
            refused.push((accel.clone(), e));
        }
    }
    refused
}

/// Modifier tokens. Keycode lookup parses them out and ignores them; the PTT
/// event tap enforces the configured modifier mask separately through
/// [`ptt_modifiers`].
const PTT_MODIFIERS: [&str; 10] = [
    "cmd", "command", "ctrl", "control", "alt", "option", "shift", "meta", "super", "fn",
];

/// macOS virtual keycode (`kVK_*`) for the single key named by a PTT
/// accelerator, or `None` when no one known key remains. Modifiers are ignored
/// by design — `"Cmd+Shift+F8"` still resolves to F8 — and `key`/`digit`
/// prefixes from DOM-style captures are stripped.
///
/// Codes are in the same space as `ptt::DEFAULT_PTT_KEYCODE` (100 = F8), the
/// space `EventField::KEYBOARD_EVENT_KEYCODE` reports.
pub fn ptt_keycode(accel: &str) -> Option<i64> {
    keycode_for_key(&ptt_key_token(accel)?)
}

pub const MOD_SHIFT: u32 = 1 << 0;
pub const MOD_ALT: u32 = 1 << 1;
pub const MOD_CTRL: u32 = 1 << 2;
pub const MOD_CMD: u32 = 1 << 3;
pub const MOD_FN: u32 = 1 << 4;

/// Modifier bitmask of `accel` — the enforcement side of [`ptt_keycode`].
/// `"Alt+Shift+V"` → `MOD_ALT | MOD_SHIFT`; `"F8"` → `0` (bare key).
pub fn ptt_modifiers(accel: &str) -> u32 {
    accelerator_tokens(accel)
        .into_iter()
        .filter(|token| PTT_MODIFIERS.contains(&token.as_str()))
        .fold(0u32, |mask, token| {
            mask
                | match token.as_str() {
                    "shift" => MOD_SHIFT,
                    "alt" | "option" => MOD_ALT,
                    "ctrl" | "control" => MOD_CTRL,
                    "cmd" | "command" | "meta" | "super" => MOD_CMD,
                    "fn" => MOD_FN,
                    _ => 0,
                }
        })
}

/// The lone non-modifier token of `accel`, normalized (`"KeyR"` → `"r"`,
/// `"Digit1"` → `"1"`). `None` when there is no key or more than one.
fn ptt_key_token(accel: &str) -> Option<String> {
    let mut keys = accelerator_tokens(accel)
        .into_iter()
        .filter(|token| !token.is_empty() && !PTT_MODIFIERS.contains(&token.as_str()))
        .map(|token| token.trim_start_matches("digit").to_string());
    let key = keys.next()?;
    if keys.next().is_some() {
        return None;
    }
    Some(key)
}

/// Hardware keycodes from Carbon's `Events.h`: `kVK_ANSI_*`, `kVK_F*`,
/// `kVK_Space`, `kVK_Return`, `kVK_Tab`, `kVK_Escape`.
fn keycode_for_key(key: &str) -> Option<i64> {
    let code = match key {
        "a" => 0,
        "s" => 1,
        "d" => 2,
        "f" => 3,
        "h" => 4,
        "g" => 5,
        "z" => 6,
        "x" => 7,
        "c" => 8,
        "v" => 9,
        "b" => 11,
        "q" => 12,
        "w" => 13,
        "e" => 14,
        "r" => 15,
        "y" => 16,
        "t" => 17,
        "1" => 18,
        "2" => 19,
        "3" => 20,
        "4" => 21,
        "6" => 22,
        "5" => 23,
        "9" => 25,
        "7" => 26,
        "8" => 28,
        "0" => 29,
        "o" => 31,
        "u" => 32,
        "i" => 34,
        "p" => 35,
        "return" | "enter" => 36,
        "l" => 37,
        "j" => 38,
        "k" => 40,
        "n" => 45,
        "m" => 46,
        "tab" => 48,
        "space" => 49,
        "escape" | "esc" => 53,
        "f5" => 96,
        "f6" => 97,
        "f7" => 98,
        "f3" => 99,
        "f8" => 100,
        "f9" => 101,
        "f11" => 103,
        "f10" => 109,
        "f12" => 111,
        "f4" => 118,
        "f2" => 120,
        "f1" => 122,
        _ => return None,
    };
    Some(code)
}

/// True when `accel` duplicates one of `capture_accels` under the shared
/// normalization (`"Option + Shift + R"` == `"Alt+Shift+R"`). Token order and
/// spacing do not matter.
pub fn ptt_conflict(accel: &str, capture_accels: &[&str]) -> bool {
    let tokens = accelerator_tokens(accel);
    capture_accels
        .iter()
        .any(|candidate| accelerator_tokens(candidate) == tokens)
}

fn validate_mappable(accel: &str, purpose: &str) -> Result<(), String> {
    if accel.trim().is_empty() {
        return Err(format!("Press a key to use for {purpose}."));
    }
    if ptt_keycode(accel).is_none() {
        return Err(format!(
            "{accel} can't be used for {purpose}. Try a letter, a number, F1–F12, Space, Return, Tab or Escape."
        ));
    }
    Ok(())
}

fn validate_hotkey_against_capture<'a>(
    accel: &str,
    purpose: &str,
    capture_accels: impl Iterator<Item = &'a str>,
) -> Result<(), String> {
    validate_mappable(accel, purpose)?;
    if capture_accels
        .into_iter()
        .any(|saved| ptt_conflict(accel, &[saved]))
    {
        return Err(format!(
            "{accel} is already a capture shortcut — choose a different key."
        ));
    }
    Ok(())
}

/// Validates a candidate push-to-talk accelerator against the built-in
/// capture defaults. The `Err` string is shown verbatim in the Settings
/// window, so it is plain language.
pub fn validate_ptt_hotkey(accel: &str) -> Result<(), String> {
    validate_hotkey_against_capture(accel, "push-to-talk", ALL_ACCELERATORS.iter().copied())
}

/// Validates a candidate push-to-talk accelerator against the capture chords
/// saved in settings, not the compile-time defaults.
pub fn validate_ptt_hotkey_with_settings(
    accel: &str,
    settings: &crate::settings::Settings,
) -> Result<(), String> {
    let configured = configured_capture_accelerators(settings);
    validate_hotkey_against_capture(
        accel,
        "push-to-talk",
        configured.iter().map(|(_, saved)| saved.as_str()),
    )?;
    if ptt_conflict(accel, &[settings.dismiss_hotkey.as_str()]) {
        return Err("That key is already the dismiss hotkey.".to_string());
    }
    Ok(())
}

/// Validates a capture slot's candidate chord against blank/unmappable input
/// and the other saved capture slots, push-to-talk and dismiss chords.
pub fn validate_capture_hotkey(
    intent: CaptureIntent,
    accel: &str,
    settings: &crate::settings::Settings,
) -> Result<(), String> {
    validate_mappable(accel, "this capture shortcut")?;
    for (slot, saved) in configured_capture_accelerators(settings) {
        if slot != intent && ptt_conflict(accel, &[saved.as_str()]) {
            return Err(format!(
                "{accel} is already the {} capture shortcut — choose a different key.",
                capture_slot_label(slot)
            ));
        }
    }
    if ptt_conflict(accel, &[settings.ptt_hotkey.as_str()]) {
        return Err(format!(
            "{accel} is already the push-to-talk hotkey — choose a different key."
        ));
    }
    if ptt_conflict(accel, &[settings.dismiss_hotkey.as_str()]) {
        return Err(format!(
            "{accel} is already the dismiss hotkey — choose a different key."
        ));
    }
    Ok(())
}

/// Settings UI entry point: validates a candidate PTT hotkey against the
/// saved profile before it is persisted through `set_settings`.
#[tauri::command]
pub fn validate_hotkey(app: tauri::AppHandle, accel: String) -> Result<(), String> {
    validate_ptt_hotkey_with_settings(&accel, &crate::settings::load(&app))
}

/// The dismiss hotkey must be mappable, must not collide with a saved capture
/// shortcut, and must differ from the saved push-to-talk key (both are live at
/// once, so a clash would make one of them dead).
pub fn validate_dismiss_hotkey_with_settings(
    accel: &str,
    settings: &crate::settings::Settings,
) -> Result<(), String> {
    let configured = configured_capture_accelerators(settings);
    validate_hotkey_against_capture(
        accel,
        "the dismiss hotkey",
        configured.iter().map(|(_, saved)| saved.as_str()),
    )?;
    if ptt_conflict(accel, &[settings.ptt_hotkey.as_str()]) {
        return Err("That key is already the push-to-talk hotkey.".to_string());
    }
    Ok(())
}

#[tauri::command]
pub fn validate_dismiss_hotkey(app: tauri::AppHandle, accel: String) -> Result<(), String> {
    validate_dismiss_hotkey_with_settings(&accel, &crate::settings::load(&app))
}

/// Settings UI entry point for the three capture slots. Exposed to the UI as
/// `validate_capture_hotkey`.
#[tauri::command(rename = "validate_capture_hotkey")]
pub fn validate_capture_hotkey_command(
    app: tauri::AppHandle,
    intent: CaptureIntent,
    accel: String,
) -> Result<(), String> {
    validate_capture_hotkey(intent, &accel, &crate::settings::load(&app))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configured_capture_hotkeys_dispatch_their_intents() {
        let defaults = crate::settings::Settings::default();
        let configured_defaults = configured_capture_accelerators(&defaults);
        assert_eq!(
            configured_defaults,
            [
                (CaptureIntent::Region, "Alt+Shift+R".to_string()),
                (CaptureIntent::Window, "Alt+Shift+W".to_string()),
                (CaptureIntent::Fullscreen, "Alt+Shift+F".to_string()),
            ]
        );
        for (intent, accel) in &configured_defaults {
            assert_eq!(
                intent_for_configured_accelerator(accel, &configured_defaults),
                Some(*intent),
                "{accel}"
            );
        }

        let rebound = crate::settings::Settings {
            capture_region_hotkey: "Ctrl+Shift+1".to_string(),
            capture_window_hotkey: "Ctrl+Shift+2".to_string(),
            capture_fullscreen_hotkey: "Ctrl+Shift+3".to_string(),
            ..crate::settings::Settings::default()
        };
        let configured = configured_capture_accelerators(&rebound);
        assert_eq!(
            configured,
            [
                (CaptureIntent::Region, "Ctrl+Shift+1".to_string()),
                (CaptureIntent::Window, "Ctrl+Shift+2".to_string()),
                (CaptureIntent::Fullscreen, "Ctrl+Shift+3".to_string()),
            ]
        );
        for (intent, accel) in &configured {
            assert_eq!(
                intent_for_configured_accelerator(accel, &configured),
                Some(*intent),
                "{accel}"
            );
        }
        assert_eq!(
            intent_for_configured_accelerator("ctrl + shift + 2", &configured),
            Some(CaptureIntent::Window)
        );
        assert_eq!(
            intent_for_configured_accelerator("Alt+Shift+R", &configured),
            None,
            "the old default must not fire a slot that was rebound"
        );
    }

    #[test]
    fn accelerators_round_trip() {
        for intent in [
            CaptureIntent::Region,
            CaptureIntent::Window,
            CaptureIntent::Fullscreen,
        ] {
            assert_eq!(intent_from_accelerator(accelerator(intent)), Some(intent));
        }
    }

    #[test]
    fn parsing_is_case_and_space_insensitive() {
        assert_eq!(
            intent_from_accelerator("ALT+SHIFT+F"),
            Some(CaptureIntent::Fullscreen)
        );
        assert_eq!(
            intent_from_accelerator("Alt + Shift + W"),
            Some(CaptureIntent::Window)
        );
    }

    #[test]
    fn unknown_accelerators_are_ignored() {
        assert_eq!(intent_from_accelerator("Cmd+Q"), None);
        assert_eq!(intent_from_accelerator(""), None);
    }

    #[test]
    fn plugin_shortcut_display_round_trips() {
        use tauri_plugin_global_shortcut::Shortcut;
        for accelerator in ALL_ACCELERATORS {
            let shortcut: Shortcut = accelerator
                .parse()
                .unwrap_or_else(|e| panic!("parse {accelerator}: {e:?}"));
            let displayed = shortcut.to_string();
            assert_eq!(
                intent_from_accelerator(&displayed),
                intent_from_accelerator(accelerator),
                "display form {displayed:?} of {accelerator} lost its intent"
            );
        }
    }

    #[test]
    fn ptt_keycode_maps_every_required_key_family() {
        for (name, code) in [
            ("F1", 122),
            ("F2", 120),
            ("F3", 99),
            ("F4", 118),
            ("F5", 96),
            ("F6", 97),
            ("F7", 98),
            ("F8", 100),
            ("F9", 101),
            ("F10", 109),
            ("F11", 103),
            ("F12", 111),
            ("Space", 49),
            ("Return", 36),
            ("Tab", 48),
            ("Escape", 53),
        ] {
            assert_eq!(ptt_keycode(name), Some(code), "{name}");
        }
        for c in 'a'..='z' {
            assert!(ptt_keycode(&c.to_string()).is_some(), "letter {c}");
        }
        for c in '0'..='9' {
            assert!(ptt_keycode(&c.to_string()).is_some(), "digit {c}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn ptt_keycode_agrees_with_default_listener_keycode() {
        assert_eq!(ptt_keycode("F8"), Some(crate::ptt::DEFAULT_PTT_KEYCODE));
    }

    #[test]
    fn ptt_keycode_ignores_modifiers_and_ui_prefixes() {
        assert_eq!(ptt_keycode("Cmd+Shift+F8"), Some(100));
        assert_eq!(ptt_keycode("Option + Alt + Space"), Some(49));
        assert_eq!(ptt_keycode("Control+KeyR"), Some(15));
        assert_eq!(ptt_keycode("Digit1"), Some(18));
        assert_eq!(ptt_keycode("enter"), Some(36));
        assert_eq!(ptt_keycode("ESC"), Some(53));
    }

    #[test]
    fn ptt_keycode_rejects_unmappable_or_ambiguous_accelerators() {
        assert_eq!(ptt_keycode(""), None);
        assert_eq!(ptt_keycode("Shift"), None);
        assert_eq!(ptt_keycode("Shift+Alt"), None);
        assert_eq!(ptt_keycode("F13"), None);
        assert_eq!(ptt_keycode("MediaPlayPause"), None);
        assert_eq!(ptt_keycode("A+B"), None);
    }

    #[test]
    fn ptt_conflict_matches_every_capture_accelerator() {
        for accel in ALL_ACCELERATORS {
            assert!(ptt_conflict(accel, &ALL_ACCELERATORS), "{accel}");
        }
    }

    #[test]
    fn ptt_conflict_is_case_space_and_order_insensitive() {
        assert!(ptt_conflict("ALT+SHIFT+R", &ALL_ACCELERATORS));
        assert!(ptt_conflict("Alt + Shift + W", &ALL_ACCELERATORS));
        assert!(ptt_conflict("Option+Shift+F", &ALL_ACCELERATORS));
        assert!(ptt_conflict("Shift+Alt+R", &ALL_ACCELERATORS));
    }

    #[test]
    fn ptt_conflict_leaves_free_keys_alone() {
        assert!(!ptt_conflict("F8", &ALL_ACCELERATORS));
        assert!(!ptt_conflict("Cmd+Shift+F8", &ALL_ACCELERATORS));
        assert!(!ptt_conflict("Alt+Shift", &ALL_ACCELERATORS));
        assert!(!ptt_conflict("", &ALL_ACCELERATORS));
    }

    #[test]
    fn validate_accepts_rebindable_keys() {
        assert!(validate_ptt_hotkey("F8").is_ok());
        assert!(validate_ptt_hotkey("Cmd+Shift+Space").is_ok());
        assert!(validate_ptt_hotkey("KeyQ").is_ok());
        assert!(validate_ptt_hotkey("Digit7").is_ok());
    }

    #[test]
    fn validate_rejects_capture_shortcut_conflicts() {
        for accel in ALL_ACCELERATORS {
            let err = validate_ptt_hotkey(accel).expect_err("capture accelerator must conflict");
            assert!(err.contains(accel), "error must name the shortcut: {err}");
        }
        assert!(validate_ptt_hotkey("Option + Shift + W").is_err());
    }

    #[test]
    fn validate_rejects_unmappable_keys_with_plain_reason() {
        for bad in ["", "   ", "F13", "MediaPlayPause", "Shift"] {
            let err = validate_ptt_hotkey(bad).expect_err("must reject");
            assert!(!err.trim().is_empty());
        }
        assert!(validate_ptt_hotkey("F13").unwrap_err().contains("F13"));
    }

    #[test]
    fn validate_hotkey_command_delegates_to_validator() {
        let settings = crate::settings::Settings::default();
        assert_eq!(validate_ptt_hotkey_with_settings("F8", &settings), Ok(()));
        assert!(validate_ptt_hotkey_with_settings("Alt+Shift+R", &settings).is_err());
    }

    #[test]
    fn capture_hotkey_conflicts_cover_capture_ptt_and_dismiss() {
        let defaults = crate::settings::Settings::default();
        let saved = crate::settings::Settings {
            capture_region_hotkey: "Alt+Shift+1".to_string(),
            capture_window_hotkey: "Alt+Shift+2".to_string(),
            capture_fullscreen_hotkey: "Alt+Shift+3".to_string(),
            ptt_hotkey: "Alt+Shift+V".to_string(),
            dismiss_hotkey: "Alt+Shift+D".to_string(),
            ..crate::settings::Settings::default()
        };

        // Blank or unmappable candidate chords are refused with a plain reason.
        for bad in ["", "   ", "F13", "MediaPlayPause", "Shift"] {
            let err = validate_capture_hotkey(CaptureIntent::Region, bad, &saved)
                .expect_err("must reject blank or unmappable capture chord");
            assert!(!err.trim().is_empty(), "{bad:?}");
        }

        // Another saved capture slot is refused, including alias/order/space forms.
        let err = validate_capture_hotkey(CaptureIntent::Region, "Alt+Shift+2", &saved)
            .expect_err("window slot clash");
        assert!(err.contains("Alt+Shift+2"), "{err}");
        assert!(
            validate_capture_hotkey(CaptureIntent::Region, "option + shift + 2", &saved).is_err()
        );
        // Its own saved chord is still acceptable on re-save.
        assert!(validate_capture_hotkey(CaptureIntent::Region, "Alt+Shift+1", &saved).is_ok());

        // Saved push-to-talk and dismiss chords are refused for a capture slot.
        let err = validate_capture_hotkey(CaptureIntent::Window, "Alt+Shift+V", &saved)
            .expect_err("saved ptt clash");
        assert!(err.to_lowercase().contains("push-to-talk"), "{err}");
        let err = validate_capture_hotkey(CaptureIntent::Fullscreen, "Alt+Shift+D", &saved)
            .expect_err("saved dismiss clash");
        assert!(err.to_lowercase().contains("dismiss"), "{err}");
        assert!(validate_capture_hotkey(CaptureIntent::Window, "option + shift + d", &saved).is_err());

        // The old defaults are free once the saved capture slots were rebound.
        assert!(validate_capture_hotkey(CaptureIntent::Region, "Alt+Shift+W", &saved).is_ok());

        // PTT and dismiss validators read the saved capture fields, not constants.
        for saved_capture in [
            saved.capture_region_hotkey.as_str(),
            saved.capture_window_hotkey.as_str(),
            saved.capture_fullscreen_hotkey.as_str(),
        ] {
            assert!(
                validate_ptt_hotkey_with_settings(saved_capture, &saved).is_err(),
                "ptt must refuse saved capture {saved_capture}"
            );
            assert!(
                validate_dismiss_hotkey_with_settings(saved_capture, &saved).is_err(),
                "dismiss must refuse saved capture {saved_capture}"
            );
        }
        assert!(validate_ptt_hotkey_with_settings("Alt+Shift+R", &saved).is_ok());
        assert!(validate_dismiss_hotkey_with_settings("Alt+Shift+W", &saved).is_ok());
        // Dismiss still refuses the saved push-to-talk chord through shared normalization.
        assert!(validate_dismiss_hotkey_with_settings("Alt+Shift+V", &saved).is_err());
        assert!(validate_dismiss_hotkey_with_settings("option + shift + v", &saved).is_err());
        // PTT likewise refuses the saved dismiss chord in both directions.
        assert!(validate_ptt_hotkey_with_settings("Alt+Shift+D", &saved).is_err());
        assert!(validate_ptt_hotkey_with_settings("option + shift + d", &saved).is_err());
        assert!(validate_ptt_hotkey_with_settings("Alt+Shift+V", &saved).is_ok());

        // Defaults: capture slots refuse each other's chords and saved PTT/dismiss.
        assert!(validate_capture_hotkey(CaptureIntent::Region, "Alt+Shift+W", &defaults).is_err());
        assert!(validate_capture_hotkey(CaptureIntent::Region, "Alt+Shift+V", &defaults).is_err());
        assert!(validate_capture_hotkey(CaptureIntent::Region, "Alt+Shift+D", &defaults).is_err());
        assert!(validate_ptt_hotkey_with_settings("Alt+Shift+F", &defaults).is_err());
        assert!(validate_ptt_hotkey_with_settings("Alt+Shift+D", &defaults).is_err());
        assert!(validate_dismiss_hotkey_with_settings("Alt+Shift+R", &defaults).is_err());
    }

    #[test]
    fn capture_hotkeys_register_each_slot_independently() {
        let configured = configured_capture_accelerators(&crate::settings::Settings::default());
        let mut attempted: Vec<String> = Vec::new();
        let refused = register_capture_accelerators(&configured, |accel| {
            attempted.push(accel.to_string());
            if accel == configured[0].1 {
                Err("already registered by another app".to_string())
            } else {
                Ok(())
            }
        });
        assert_eq!(
            attempted,
            vec![
                "Alt+Shift+R".to_string(),
                "Alt+Shift+W".to_string(),
                "Alt+Shift+F".to_string(),
            ],
            "a refused slot must not stop the other two from registering"
        );
        assert_eq!(
            refused,
            vec![(
                "Alt+Shift+R".to_string(),
                "already registered by another app".to_string()
            )]
        );
    }
}
