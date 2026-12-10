//! Tray icon + menu (M0). RFC-0002 §4.2 — accessory-resident, no windows.
//!
//! The tray is the honest state surface (docs/DESIGN.md `components.tray-menu`):
//! the offline kill-switch and capture pause live here as checkboxes, and the
//! icon mirrors the persisted state so the tray alone tells the truth.

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::Emitter;

use crate::capture_store::{self, ForgottenDay, LocalDay, Trimmed};
use crate::live_context::{LiveContext, LiveMark};
use crate::{hotkeys, power, settings};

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
/// The meeting control's id: the one line that starts and stops a call.
pub const MEETING_ITEM_ID: &str = "meeting_toggle";

/// The id of R6's watch mark: the row naming the window being watched. A
/// record, never a control — pressing it has nothing to do — and it is rewritten
/// in place by [`note_watch`] on every tick.
pub const WATCH_ITEM_ID: &str = "watching";

/// The id of R6's stop control. Its own id, never the mark's: the mark is a
/// record an accident can read, and the stop is the click that releases the
/// watch, so the two cannot share a line.
pub const STOP_WATCH_ITEM_ID: &str = "stop_watch";

/// The installed last-trim item, kept so [`note_trim`] can rewrite its words
/// without rebuilding the menu. The item's own text is the record — there is no
/// second copy of the state to keep in step, and nothing to persist.
static LAST_TRIM_ITEM: std::sync::OnceLock<MenuItem<tauri::Wry>> = std::sync::OnceLock::new();

/// The installed forget-today item, kept so [`refresh_forget_line`] can rewrite
/// its words and its enabled state as the day fills without rebuilding the menu.
static FORGET_ITEM: std::sync::OnceLock<MenuItem<tauri::Wry>> = std::sync::OnceLock::new();
/// The one meeting control: "Start Meeting" while idle, "Stop Meeting" while a
/// call records. Rewritten in place by [`refresh_meeting_line`].
static MEETING_ITEM: std::sync::OnceLock<MenuItem<tauri::Wry>> = std::sync::OnceLock::new();

/// The id of the live-context row (R3 of `docs/prd/live-companion.md`). Its own
/// id like every other record line: the tray is the surface that says whether
/// the app is watching the screen, so the answer cannot be written over by a
/// trim report or sit behind a settings window.
pub const LIVE_ITEM_ID: &str = "live_context";

/// The installed live-context row, kept so [`refresh_live_line`] can rewrite its
/// words when the switch or the pause moves without rebuilding the menu.
static LIVE_ITEM: std::sync::OnceLock<MenuItem<tauri::Wry>> = std::sync::OnceLock::new();

/// The installed watch mark, kept so a tick can rewrite the row without
/// rebuilding the menu; its text is the state, like every other record here.
static WATCH_ITEM: std::sync::OnceLock<MenuItem<tauri::Wry>> = std::sync::OnceLock::new();

/// The installed stop control. Its enabled state is the only thing 
/// [`note_watch`] changes: the words are the control's name, and a live stop is
/// the whole state a click needs.
static STOP_WATCH_ITEM: std::sync::OnceLock<MenuItem<tauri::Wry>> = std::sync::OnceLock::new();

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

/// What a click on the forget line did, in the words the tooltip carries: how
/// many captures went and how many notes were marked in the same pass, both
/// read from `forget_local_day`'s own report so neither counts a second truth.
///
/// A destructive click with no answer is indistinguishable from a click that
/// did nothing, which is why the result is said and not assumed. Zero notes is
/// said in words, like every other empty count on the tray.
fn forgotten_label(forgotten: &ForgottenDay) -> String {
    let captures = forgotten.captures.capture_ids.len();
    let captured = match captures {
        1 => "1 capture".to_string(),
        n => format!("{n} captures"),
    };
    let notes = match forgotten.marked_memory {
        0 => "no notes marked".to_string(),
        1 => "1 note marked".to_string(),
        n => format!("{n} notes marked"),
    };
    format!("Ruoxi — forgot {captured} · {notes}")
}

/// Today as this machine reads it: the local day the tray's count and its
/// delete both select, named from the clock and the offset once so the click
/// and the line it came from cannot disagree about which day it is.
fn today_local() -> LocalDay {
    capture_store::local_day(capture_store::now_ms(), capture_store::local_utc_offset_secs())
}

/// Forgets `day` in the store at `root` and answers what the click should say.
///
/// Kept free of Tauri so a test can hold the whole click to its report: the day
/// goes through `forget_local_day`, which removes the rows inside the day's
/// half-open range and marks the notes that cited them in the same pass, and the
/// words come from that report rather than from a count read afterwards.
fn forget_day_at(root: &std::path::Path, day: &LocalDay) -> std::result::Result<String, String> {
    let forgotten = capture_store::forget_local_day(root, day)?;
    Ok(forgotten_label(&forgotten))
}

/// Says something on the tray's tooltip — the one channel the tray has for a
/// result that outlives the click. Best effort, like every other tray write: a
/// missing tray costs the sentence, never the delete.
fn say(app: &tauri::AppHandle, text: &str) {
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_tooltip(Some(text));
    }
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

/// The words the live-context row carries: the state the buffer is in, said in
/// the tray rather than left to be inferred from an icon that means something
/// else. `Terminal — last 40 s` while it is holding, one word when it is not.
fn live_label(mark: &LiveMark) -> String {
    match mark {
        LiveMark::Off => "Live Context: Off".to_string(),
        LiveMark::Paused => "Live Context: Paused".to_string(),
        LiveMark::LowPower => "Live Context: Paused on Low Power".to_string(),
        LiveMark::Asleep => "Live Context: Paused — Display Asleep".to_string(),
        LiveMark::Waiting => "Live Context: Waiting for a Frame".to_string(),
        LiveMark::Watch { .. } => format!("Live Context: {}", mark.label()),
    }
}

/// Re-derives the tray icon from persisted settings (paused wins over idle;
/// the offline kill-switch is carried in words, not in the glyph).
pub fn refresh_icon(app: &tauri::AppHandle) {
    let current = settings::load(app);
    apply_variant(app, state_variant(current.pause_captures));
    // The row follows the same settings the icon does: the switch and
    // `pause_captures` decide what the tray says about live context, and so
    // does the machine's own state (R4) — a Mac in low power or with its
    // display asleep is not watching, whatever the switch says. A caller
    // holding a running buffer passes its own mark instead
    // (`refresh_live_line`).
    let mark = LiveContext::from_settings(&current)
        .with_power(power::current())
        .mark();
    refresh_live_line(app, &mark);
}

/// Writes the live-context row: `mark` is what the buffer is in — off, paused,
/// waiting, or the window and seconds it is holding — and the row is the one
/// place the tray says so without a click.
///
/// Applied on the main thread like every other tray write; a failure is logged
/// and the previous words stay rather than the row going blank.
pub fn refresh_live_line(app: &tauri::AppHandle, mark: &LiveMark) {
    let label = live_label(mark);
    let runner = app.clone();
    let _ = runner.run_on_main_thread(move || {
        let Some(item) = LIVE_ITEM.get() else {
            eprintln!("ruoxi: live-context line skipped: tray menu not installed");
            return;
        };
        if let Err(e) = item.set_text(label) {
            eprintln!("ruoxi: live-context line text failed: {e}");
        }
    });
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

/// Rewrites the meeting line from the recorder's own state: idle is a start, a
/// recording call is a stop. Called by both routes that change it — the tray and
/// the panel's `meeting_stop` — so the line never disagrees with the banner.
pub fn refresh_meeting_line(app: &tauri::AppHandle) {
    let label = if crate::meeting_recorder::is_recording() {
        "Stop Meeting"
    } else {
        "Start Meeting"
    };
    let runner = app.clone();
    let _ = runner.run_on_main_thread(move || {
        let Some(item) = MEETING_ITEM.get() else {
            eprintln!("ruoxi: meeting line skipped: tray menu not installed");
            return;
        };
        if let Err(e) = item.set_text(label) {
            eprintln!("ruoxi: meeting line text failed: {e}");
        }
    });
}

/// Rewrites the tray's watch mark and its stop control from the live watch
/// (R6 of `docs/prd/coach-the-game.md`): the row names the window and what the
/// buffer holds, and the stop is live only while there is a watch to stop.
///
/// Called on every tick — the count and the backing-off note are only as true
/// as the last tick — and on start and stop, so the menu cannot show a watch that
/// was released. Applied on the main thread like [`note_trim`]; a failure is
/// logged and the previous words stay rather than the row going blank.
pub fn note_watch(app: &tauri::AppHandle, mark: &crate::watcher::WatchMark) {
    let label = mark.label();
    let can_stop = mark.can_stop();
    let runner = app.clone();
    let _ = runner.run_on_main_thread(move || {
        if let Some(item) = WATCH_ITEM.get() {
            if let Err(e) = item.set_text(label) {
                eprintln!("ruoxi: watch mark failed: {e}");
            }
        }
        if let Some(item) = STOP_WATCH_ITEM.get() {
            if let Err(e) = item.set_enabled(can_stop) {
                eprintln!("ruoxi: stop control failed: {e}");
            }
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
    // A meeting is started and stopped from here (R8): the same line changes
    // its word while a call records, so there is one control, not two.
    let meeting = MenuItem::with_id(app, MEETING_ITEM_ID, "Start Meeting", true, None::<&str>)?;
    let _ = MEETING_ITEM.set(meeting.clone());
    let capture_window =
        MenuItem::with_id(app, "capture_window", "Capture Window", true, None::<&str>)?;
    let capture_fullscreen = MenuItem::with_id(
        app,
        "capture_fullscreen",
        "Capture Whole Screen",
        true,
        None::<&str>,
    )?;
    // R6 of `docs/prd/coach-the-game.md`: the watch's three lines. The start
    // control nominates the frontmost window — the same window a one-shot
    // capture takes — the mark is a disabled record the ticker rewrites, and the
    // stop installs dead, because nothing is being watched at launch.
    let watch_frontmost = MenuItem::with_id(
        app,
        "watch_frontmost",
        "Watch the Frontmost Window",
        true,
        None::<&str>,
    )?;
    let watching = MenuItem::with_id(
        app,
        WATCH_ITEM_ID,
        crate::watcher::WatchMark::default().label(),
        false,
        None::<&str>,
    )?;
    let stop_watch = MenuItem::with_id(
        app,
        STOP_WATCH_ITEM_ID,
        "Stop Watching",
        false,
        None::<&str>,
    )?;
    // Registered before the menu is built, so a watch that starts while the app
    // is still starting has rows to write to.
    let _ = WATCH_ITEM.set(watching.clone());
    let _ = STOP_WATCH_ITEM.set(stop_watch.clone());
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
    // R3: what the tray says about live context, read from the settings that
    // just loaded — off on a fresh profile, paused under `pause_captures` —
    // and from the machine (R4), which stops the feed on low power or a
    // sleeping display.
    let current_live = LiveContext::from_settings(&current)
        .with_power(power::current())
        .mark();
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
    // R3: the tray is where "is it watching me?" is answered. A record line,
    // not a control — the switch is the person's, in settings — installed with
    // the state the settings describe and rewritten in place as it changes.
    let live = MenuItem::with_id(
        app,
        LIVE_ITEM_ID,
        live_label(&current_live),
        false,
        None::<&str>,
    )?;
    // Registered before the menu is built, so a switch or a pause moved while
    // the app is starting has a row to write to.
    let _ = LIVE_ITEM.set(live.clone());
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
            &watch_frontmost,
            &watching,
            &stop_watch,
            &last_trim,
            &meeting,
            &forget_today,
            &live,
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
            MEETING_ITEM_ID => {
                if crate::meeting_recorder::is_recording() {
                    if let Err(e) = crate::meeting_capture::meeting_stop(app.clone(), None) {
                        eprintln!("ruoxi: meeting stop failed: {e}");
                    }
                } else if let Err(e) = crate::meeting_capture::meeting_start(app.clone(), None) {
                    eprintln!("ruoxi: meeting start failed: {e}");
                }
                refresh_meeting_line(app);
            }
            // R6: one window at a time, started from the window the person is
            // already looking at — a nomination that costs no drag.
            "watch_frontmost" => {
                if crate::coach::watch_frontmost(app) {
                    say(app, "Ruoxi — watching the frontmost window");
                } else {
                    say(app, "Ruoxi — no window to watch");
                }
            }
            // R6's stop: the stream is released and the buffer dropped, so the
            // report is a count of frames that no longer exist — never a save.
            STOP_WATCH_ITEM_ID => match crate::coach::stop(app) {
                Some(stopped) => {
                    let noun = if stopped.frames_dropped == 1 {
                        "frame"
                    } else {
                        "frames"
                    };
                    say(
                        app,
                        &format!(
                            "Ruoxi — stopped watching {} · {} {noun} dropped",
                            stopped.target.label(),
                            stopped.frames_dropped
                        ),
                    );
                }
                None => say(app, "Ruoxi — nothing was being watched"),
            },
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
            FORGET_ITEM_ID => {
                // RFC-0003:134's delete-day, taken for the day the line named.
                // The tooltip says what went — the only surface a result that
                // outlives the menu can be read on — and the line is re-read
                // from the store afterwards, so it states the day as it now is
                // (empty, and unclickable) instead of the count it offered.
                use tauri::Manager;
                let report = match app.path().app_data_dir() {
                    Ok(root) => forget_day_at(&root, &today_local()),
                    Err(e) => Err(format!("app data dir unavailable: {e}")),
                };
                match report {
                    Ok(words) => {
                        say(app, &words);
                        refresh_forget_line(app);
                    }
                    Err(e) => {
                        eprintln!("ruoxi: forget failed: {e}");
                        say(app, "Ruoxi — forget failed");
                    }
                }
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
    fn the_live_row_says_what_the_tray_is_holding() {
        // R3 of `docs/prd/live-companion.md`: the tray is where the person sees
        // whether the app is watching, so the row carries the state in words
        // instead of leaving it to an icon that means something else.
        assert_eq!(live_label(&LiveMark::Off), "Live Context: Off");
        assert_eq!(live_label(&LiveMark::Paused), "Live Context: Paused");
        assert_eq!(
            live_label(&LiveMark::LowPower),
            "Live Context: Paused on Low Power",
            "R4: the row says the Mac stopped it, not that the person did"
        );
        assert_eq!(
            live_label(&LiveMark::Asleep),
            "Live Context: Paused — Display Asleep",
            "R4: a sleeping display has its own words"
        );
        assert_eq!(
            live_label(&LiveMark::Waiting),
            "Live Context: Waiting for a Frame"
        );
        assert_eq!(
            live_label(&LiveMark::Watch {
                app: "Terminal".to_string(),
                secs: 40
            }),
            "Live Context: Terminal — last 40 s",
            "a holding buffer names the window and the seconds it covers"
        );

        // Its own id: the trim record and the forget control rewrite their own
        // lines in place, and a shared id would let one overwrite another.
        assert_ne!(LIVE_ITEM_ID, TRIM_ITEM_ID);
        assert_ne!(LIVE_ITEM_ID, FORGET_ITEM_ID);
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
    fn a_forget_reads_back_in_words() {
        // The click's report: what went and how many notes were marked in the
        // same pass, in the words the tooltip carries. A destructive click with
        // no answer is indistinguishable from one that did nothing.
        let seven = ForgottenDay {
            captures: crate::capture_store::DeletedCaptures {
                capture_ids: (0..7).map(|i| format!("cap_{i}")).collect(),
                removed: 7,
            },
            marked_memory: 2,
        };
        assert_eq!(
            forgotten_label(&seven),
            "Ruoxi — forgot 7 captures · 2 notes marked"
        );

        // Singulars are said as words, not as `1 captures`.
        let one = ForgottenDay {
            captures: crate::capture_store::DeletedCaptures {
                capture_ids: vec!["cap_a".to_string()],
                removed: 1,
            },
            marked_memory: 1,
        };
        assert_eq!(
            forgotten_label(&one),
            "Ruoxi — forgot 1 capture · 1 note marked"
        );

        // A day nobody cited is said plainly, like every other empty count in
        // the tray — the notes half of the report never goes blank.
        let uncited = ForgottenDay {
            captures: crate::capture_store::DeletedCaptures {
                capture_ids: vec!["cap_a".to_string(), "cap_b".to_string()],
                removed: 2,
            },
            marked_memory: 0,
        };
        assert_eq!(
            forgotten_label(&uncited),
            "Ruoxi — forgot 2 captures · no notes marked"
        );

        // The read-back the click makes: the same day counts zero afterwards,
        // so the line it just used says the day is empty and cannot be pressed
        // a second time. The words come from `forget_local_day`'s own report.
        const JAKARTA: i64 = 25_200;
        let dir = tempfile::tempdir().expect("tempdir");
        let store = crate::capture_store::CaptureStore::open(dir.path()).expect("open");
        let day = crate::capture_store::local_day(1_758_132_000_000, JAKARTA);
        for (i, image) in [b"the statement".as_slice(), b"the colleague's screen".as_slice()]
            .iter()
            .enumerate()
        {
            store
                .insert(&crate::capture_store::NewCapture {
                    scope: crate::capture_store::Scope::Region,
                    ts_ms: day.start_ms as u64 + i as u64,
                    display_id: "1".to_string(),
                    app: None,
                    window_title: None,
                    w_px: 40,
                    h_px: 30,
                    scale: 2.0,
                    image: image.to_vec(),
                    ext: "png".to_string(),
                    auto: false,
                    selection: None,
                    target_pid: None,
                })
                .expect("insert");
        }
        assert_eq!(
            crate::capture_store::count_local_day(dir.path(), &day).expect("count"),
            2,
            "the day holds the two captures the line offered"
        );

        let report = forget_day_at(dir.path(), &day).expect("forget the day");
        assert_eq!(report, "Ruoxi — forgot 2 captures · no notes marked");
        let left = crate::capture_store::count_local_day(dir.path(), &day).expect("count");
        assert_eq!(left, 0, "the day reads back empty once the click ran");
        assert_eq!(forget_label(left), "No Captures Today");
        assert!(!forget_enabled(left));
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
