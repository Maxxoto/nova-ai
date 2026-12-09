//! Tray icon + menu (M0). RFC-0002 §4.2 — accessory-resident, no windows.
//!
//! The tray is the honest state surface (docs/DESIGN.md `components.tray-menu`):
//! the offline kill-switch and capture pause live here as checkboxes, and the
//! icon mirrors the persisted state so the tray alone tells the truth.

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::Emitter;

use crate::capture_store::Trimmed;
use crate::{hotkeys, settings};

/// Binary units, the same ladder and labels the timeline's `formatBytes` uses
/// (`shell/ui/src/components/timeline/format.ts:102`), so a size reads the same
/// wherever the app says it.
const BYTE_UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];

/// What the tray says before any trim has run this session. The line is a
/// record, not a control: an empty report is the session's honest state, and
/// nothing has to guess what a store did before the app started.
const NO_TRIM: &str = "No captures trimmed this session";

/// The id of the one menu line a trim writes to. It is the whole contract
/// between the tray and the two capture routes: they rewrite the line through
/// [`note_trim`], so either route finding the item is the record working.
pub const TRIM_ITEM_ID: &str = "last_trim";

/// The id of RFC-0003 `:134`'s delete-day control. Its own id, never the trim
/// record's: [`note_trim`] rewrites `last_trim` in place, and a shared id would
/// let a trim overwrite a live control with a report.
pub const FORGET_ITEM_ID: &str = "forget_today";

/// The installed last-trim item, kept so [`note_trim`] can rewrite its words
/// without rebuilding the menu. The item's own text is the record — there is no
/// second copy of the state to keep in step, and nothing to persist.
static LAST_TRIM_ITEM: std::sync::OnceLock<MenuItem<tauri::Wry>> = std::sync::OnceLock::new();

/// The installed forget-today item, kept so [`refresh_forget_line`] can rewrite
/// its words and its enabled state as the day fills without rebuilding the menu.
static FORGET_ITEM: std::sync::OnceLock<MenuItem<tauri::Wry>> = std::sync::OnceLock::new();

/// Bytes in binary units, one decimal above the byte — `8.0 MB`, `512 B`.
/// Kept free of Tauri so the words are testable on their own.
fn format_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return format!("0 {}", BYTE_UNITS[0]);
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < BYTE_UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} {}", BYTE_UNITS[unit])
    } else {
        format!("{value:.1} {}", BYTE_UNITS[unit])
    }
}

/// The trim report in words — RFC-0003 §4.7's "tray notification when
/// trimming" (RFC-0003:133) as one line of a menu: how many captures the trim
/// took and how big they were. Empty means it took nothing, which is said
/// plainly rather than left blank.
fn trim_label(trimmed: &Trimmed) -> String {
    let count = trimmed.capture_ids.len();
    if count == 0 {
        return NO_TRIM.to_string();
    }
    let noun = if count == 1 { "capture" } else { "captures" };
    format!(
        "Last trim — {count} {noun} · {}",
        format_bytes(trimmed.bytes)
    )
}

/// RFC-0003:134's delete-day control in the words a click can be held to: the
/// title names how many captures today holds, so pressing it states what it
/// removes. A day holding nothing says so instead of offering a delete that
/// would take nothing — the count is still on the line, at zero, in words.
fn forget_label(count: usize) -> String {
    match count {
        0 => "No Captures Today".to_string(),
        1 => "Forget Today's 1 Capture".to_string(),
        n => format!("Forget Today's {n} Captures"),
    }
}

/// A delete with nothing behind it cannot be pressed: the line is live only
/// while today holds at least one capture, so an empty day has no control to
/// mis-click and the enabled state needs no second source of truth.
fn forget_enabled(count: usize) -> bool {
    count > 0
}

/// Today's capture count as this machine reads it, or `0` when the store cannot
/// be opened — a store nobody can read holds nothing a click could take, and the
/// line says so rather than the tray failing to install over it.
fn today_captures(app: &tauri::AppHandle) -> usize {
    use tauri::Manager;
    let root = match app.path().app_data_dir() {
        Ok(root) => root,
        Err(e) => {
            eprintln!("ruoxi: today's count skipped: app data dir unavailable: {e}");
            return 0;
        }
    };
    match crate::capture_store::today_count(&root) {
        Ok(count) => count,
        Err(e) => {
            eprintln!("ruoxi: today's count failed: {e}");
            0
        }
    }
}

/// The tray icon variant. The v4 design carries state by shape alone — ready
/// (capture frame), listening (centre dot), captures paused (slash) — and
/// confirms offline and the remaining states in words (menu checkbox, tooltip).
/// Paused/idle derive from persisted settings via [`state_variant`]; listening
/// is transient, applied by the push-to-talk listener via [`show_listening`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StateVariant {
    Idle,
    Listening,
    CapturesPaused,
}

/// Pure state helper (kept free of Tauri so it is unit-testable).
fn state_variant(paused: bool) -> StateVariant {
    if paused {
        StateVariant::CapturesPaused
    } else {
        StateVariant::Idle
    }
}

/// Tray-icon PNG for a variant. macOS ships the template set (pure black +
/// alpha, tinted by the OS for light/dark menu bars — the v4 glyph carries no
/// colour); other platforms ship the colored fallbacks. The `@2x` rasters are
/// the design's 16pt glyph at 2× — crisp on Retina, downsampled on 1×.
#[cfg(target_os = "macos")]
fn icon_bytes(variant: StateVariant) -> &'static [u8] {
    match variant {
        StateVariant::Idle => include_bytes!("../icons/tray/tray-idle-template@2x.png"),
        StateVariant::Listening => {
            include_bytes!("../icons/tray/tray-listening-template@2x.png")
        }
        StateVariant::CapturesPaused => {
            include_bytes!("../icons/tray/tray-captures-paused-template@2x.png")
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn icon_bytes(variant: StateVariant) -> &'static [u8] {
    match variant {
        StateVariant::Idle => include_bytes!("../icons/tray/tray-idle.png"),
        StateVariant::Listening => include_bytes!("../icons/tray/tray-listening.png"),
        StateVariant::CapturesPaused => include_bytes!("../icons/tray/tray-captures-paused.png"),
    }
}

/// Swaps the tray icon to `variant` on the main thread — matching the
/// `run_on_main_thread` style already used in `lib.rs`. Safe to call from any
/// thread; failures are logged and the tray keeps its previous icon.
fn apply_variant(app: &tauri::AppHandle, variant: StateVariant) {
    let app = app.clone();
    let runner = app.clone();
    let _ = runner.run_on_main_thread(move || {
        let Some(tray) = app.tray_by_id("main") else {
            eprintln!("ruoxi: tray icon skipped: tray 'main' not found");
            return;
        };
        match tauri::image::Image::from_bytes(icon_bytes(variant)) {
            Ok(icon) => {
                if let Err(e) = tray.set_icon_with_as_template(Some(icon), true) {
                    eprintln!("ruoxi: tray icon update failed ({variant:?}): {e}");
                }
            }
            Err(e) => eprintln!("ruoxi: tray icon decode failed ({variant:?}): {e}"),
        }
    });
}

/// Re-derives the tray icon from persisted settings (paused wins over idle;
/// the offline kill-switch is carried in words, not in the glyph).
pub fn refresh_icon(app: &tauri::AppHandle) {
    let current = settings::load(app);
    apply_variant(app, state_variant(current.pause_captures));
}

/// Shows the listening glyph while the push-to-talk mic is open.
pub fn show_listening(app: &tauri::AppHandle) {
    apply_variant(app, StateVariant::Listening);
}

/// Puts the last trim in the menu, in the words [`trim_label`] gives it.
///
/// Both capture routes call this with the report their own insert returned, so
/// the newest trim is the one on screen and a region capture says exactly what
/// a hotkey capture says. The tooltip is the transient state channel and the
/// app rewrites it mid-capture, so the menu is the one surface the notice
/// survives on.
///
/// Applied on the main thread like [`apply_variant`]; a failure is logged and
/// the previous line stays rather than the menu losing its record.
pub fn note_trim(app: &tauri::AppHandle, trimmed: &Trimmed) {
    let label = trim_label(trimmed);
    let runner = app.clone();
    let _ = runner.run_on_main_thread(move || {
        let Some(item) = LAST_TRIM_ITEM.get() else {
            eprintln!("ruoxi: trim notice skipped: tray menu not installed");
            return;
        };
        if let Err(e) = item.set_text(label) {
            eprintln!("ruoxi: trim notice failed: {e}");
        }
    });
}

/// Rewrites the forget-today line from the store: the title names today's
/// count and the line is live only while that count is above zero.
///
/// Called wherever a capture lands, because a count read once at install goes
/// stale the moment the day fills — a line promising three captures while seven
/// sit behind it is the same lie as a delete that takes the wrong day. The store
/// root is resolved here (the tray's own handle) and the menu is written on the
/// main thread like [`note_trim`]; a failure is logged and the previous words
/// stay rather than the line going blank.
pub fn refresh_forget_line(app: &tauri::AppHandle) {
    let count = today_captures(app);
    let label = forget_label(count);
    let enabled = forget_enabled(count);
    let runner = app.clone();
    let _ = runner.run_on_main_thread(move || {
        let Some(item) = FORGET_ITEM.get() else {
            eprintln!("ruoxi: forget line skipped: tray menu not installed");
            return;
        };
        if let Err(e) = item.set_text(label) {
            eprintln!("ruoxi: forget line text failed: {e}");
        }
        if let Err(e) = item.set_enabled(enabled) {
            eprintln!("ruoxi: forget line state failed: {e}");
        }
    });
}

fn send_intent(
    intents: &Option<std::sync::mpsc::Sender<hotkeys::CaptureIntent>>,
    intent: hotkeys::CaptureIntent,
) {
    if let Some(tx) = intents {
        if tx.send(intent).is_err() {
            eprintln!("ruoxi: capture worker unavailable");
        }
    }
}

pub fn install(
    app: &tauri::AppHandle,
    intents: Option<std::sync::mpsc::Sender<hotkeys::CaptureIntent>>,
) -> tauri::Result<()> {
    let current = settings::load(app);

    let pause = CheckMenuItem::with_id(
        app,
        "pause_captures",
        "Pause Captures",
        true,
        current.pause_captures,
        None::<&str>,
    )?;
    let offline = CheckMenuItem::with_id(
        app,
        "offline_mode",
        "Offline Mode",
        true,
        current.offline,
        None::<&str>,
    )?;
    let show_panel =
        MenuItem::with_id(app, "show_panel", "Show Result Panel", true, None::<&str>)?;
    let capture_region =
        MenuItem::with_id(app, "capture_region", "Capture Region", true, None::<&str>)?;
    let capture_window =
        MenuItem::with_id(app, "capture_window", "Capture Window", true, None::<&str>)?;
    let capture_fullscreen = MenuItem::with_id(
        app,
        "capture_fullscreen",
        "Capture Whole Screen",
        true,
        None::<&str>,
    )?;
    // RFC-0003:133's notice: a disabled line installed with the empty report,
    // rewritten in place by `note_trim`. Disabled because it is a record, not a
    // control — there is nothing for a click on it to do.
    let last_trim = MenuItem::with_id(
        app,
        TRIM_ITEM_ID,
        trim_label(&Trimmed::default()),
        false,
        None::<&str>,
    )?;
    // Registered before the menu is built, so a capture that trims while the
    // app is still starting has a line to write to.
    let _ = LAST_TRIM_ITEM.set(last_trim.clone());
    // RFC-0003:134's delete-day control. The title names today's count — read
    // from the store here, so the app opens knowing what the day holds — and a
    // day holding nothing installs the line disabled. `refresh_forget_line`
    // keeps it true as captures land.
    let today = today_captures(app);
    let forget_today = MenuItem::with_id(
        app,
        FORGET_ITEM_ID,
        forget_label(today),
        forget_enabled(today),
        None::<&str>,
    )?;
    // Registered before the menu is built, so the first insert of the session
    // has a line to rewrite.
    let _ = FORGET_ITEM.set(forget_today.clone());
    let settings_item = MenuItem::with_id(app, "show_settings", "Settings…", true, None::<&str>)?;
    let timeline_item = MenuItem::with_id(app, "open_timeline", "Timeline", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Ruoxi", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let sep3 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(
        app,
        &[
            &show_panel,
            &capture_region,
            &capture_window,
            &capture_fullscreen,
            &last_trim,
            &forget_today,
            &sep1,
            &timeline_item,
            &sep2,
            &pause,
            &offline,
            &sep3,
            &settings_item,
            &quit,
        ],
    )?;

    let builder = TrayIconBuilder::with_id("main")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .icon(
            tauri::image::Image::from_bytes(icon_bytes(StateVariant::Idle))
                .expect("idle tray icon"),
        )
        .tooltip("Ruoxi — starting");
    #[cfg(target_os = "macos")]
    let builder = builder.icon_as_template(true);
    builder
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "quit" => app.exit(0),
            "show_panel" => crate::panel::show(app),
            "capture_region" => send_intent(&intents, hotkeys::CaptureIntent::Region),
            "capture_window" => send_intent(&intents, hotkeys::CaptureIntent::Window),
            "capture_fullscreen" => send_intent(&intents, hotkeys::CaptureIntent::Fullscreen),
            "show_settings" => crate::settings::show(app),
            "open_timeline" => crate::timeline::show(app),
            "pause_captures" => {
                let mut s = settings::load(app);
                s.pause_captures = !s.pause_captures;
                if let Err(e) = settings::save(app, &s) {
                    eprintln!("ruoxi: failed to persist settings: {e}");
                }
                let _ = app.emit("settings:changed", &s);
                refresh_icon(app);
            }
            "offline_mode" => {
                let mut s = settings::load(app);
                s.offline = !s.offline;
                if let Err(e) = settings::save(app, &s) {
                    eprintln!("ruoxi: failed to persist settings: {e}");
                }
                let _ = app.emit("settings:changed", &s);
                refresh_icon(app);
            }
            _ => {}
        })
        .build(app)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paused_wins_over_idle() {
        assert_eq!(state_variant(true), StateVariant::CapturesPaused);
        assert_eq!(state_variant(false), StateVariant::Idle);
    }

    #[test]
    fn each_variant_maps_to_a_distinct_nonempty_icon() {
        let variants = [
            StateVariant::Idle,
            StateVariant::Listening,
            StateVariant::CapturesPaused,
        ];
        for variant in variants {
            assert!(!icon_bytes(variant).is_empty(), "{variant:?} icon is empty");
        }
        for (i, a) in variants.iter().enumerate() {
            for b in &variants[i + 1..] {
                assert!(
                    !std::ptr::eq(icon_bytes(*a), icon_bytes(*b)),
                    "{a:?} and {b:?} share an icon"
                );
            }
        }
    }

    fn trimmed(ids: &[&str], bytes: u64) -> Trimmed {
        Trimmed {
            capture_ids: ids.iter().map(|id| id.to_string()).collect(),
            bytes,
        }
    }

    #[test]
    fn the_forget_line_names_the_count() {
        // RFC-0003:134's delete-day control states what a click takes: the
        // title is today's count and nothing else, so the number on screen is
        // the number `forget_local_day` would remove.
        assert_eq!(forget_label(7), "Forget Today's 7 Captures");
        assert_eq!(forget_label(1), "Forget Today's 1 Capture");
        assert_eq!(forget_label(23), "Forget Today's 23 Captures");

        // An empty day has no control: the line still says what the day holds
        // (nothing), and the enabled state comes from the same count, so the
        // words and the click cannot disagree.
        assert_eq!(forget_label(0), "No Captures Today");
        assert!(!forget_enabled(0));
        assert!(forget_enabled(1));
        assert!(forget_enabled(7));

        // Its own id: the trim record rewrites `last_trim` in place, so a shared
        // id would let a trim replace a live control with a report of itself.
        assert_ne!(FORGET_ITEM_ID, TRIM_ITEM_ID);
    }

    #[test]
    fn the_menu_line_is_the_newest_trim_under_one_id() {
        // The menu installs the empty report's words under the one id both
        // capture routes rewrite; a second id would leave one route silently
        // unable to change the line.
        assert_eq!(TRIM_ITEM_ID, "last_trim");
        assert_eq!(trim_label(&Trimmed::default()), NO_TRIM);

        // The words come from the report they are handed and nowhere else, so
        // the newest trim is the one on screen.
        assert_ne!(
            trim_label(&trimmed(&["cap_a"], 8 * 1024 * 1024)),
            trim_label(&trimmed(&["cap_a", "cap_b"], 9 * 1024 * 1024))
        );
    }

    #[test]
    fn the_last_trim_reads_in_words() {
        // Nothing trimmed this session is said plainly, not left blank.
        assert_eq!(
            trim_label(&Trimmed::default()),
            "No captures trimmed this session"
        );

        // The gate's own examples, and the singular.
        assert_eq!(
            trim_label(&trimmed(&["cap_a"], 8 * 1024 * 1024)),
            "Last trim — 1 capture · 8.0 MB"
        );
        assert_eq!(
            trim_label(&trimmed(&["cap_a", "cap_b", "cap_c"], 12_373_197)),
            "Last trim — 3 captures · 11.8 MB"
        );

        // Binary, not decimal: 1000 bytes stays bytes while 1024 is one unit,
        // and a byte count never carries a decimal it cannot earn.
        assert_eq!(
            trim_label(&trimmed(&["cap_a"], 1000)),
            "Last trim — 1 capture · 1000 B"
        );
        assert_eq!(
            trim_label(&trimmed(&["cap_a"], 1024)),
            "Last trim — 1 capture · 1.0 KB"
        );
        assert_eq!(
            trim_label(&trimmed(&["cap_a"], 0)),
            "Last trim — 1 capture · 0 B"
        );
    }
}
