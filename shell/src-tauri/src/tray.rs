//! Tray icon + menu (M0). RFC-0002 §4.2 — accessory-resident, no windows.
//!
//! The tray is the honest state surface (docs/DESIGN.md `components.tray-menu`):
//! the offline kill-switch and capture pause live here as checkboxes, and the
//! icon mirrors the persisted state so the tray alone tells the truth.

use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::Emitter;

use crate::capture_store::{self, ForgottenDay, LocalDay, Trimmed};
use crate::live_context::LiveMark;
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
/// The meeting control's id: the one line that starts and stops a call.
pub const MEETING_ITEM_ID: &str = "meeting_toggle";
/// The coach watch mark and its stop control (R6 of `coach-the-game`): the
/// mark names the watched window, and the stop control is live only while a
/// watch is running.
pub const WATCH_MARK_ITEM_ID: &str = "coach_watch_mark";
pub const WATCH_STOP_ITEM_ID: &str = "coach_watch_stop";

/// The tray's research entry point (`docs/prd/research-entry-point.md` R1).
pub const RESEARCH_ITEM_ID: &str = "start_research";
/// The item's label, the same words the panel control uses.
pub const RESEARCH_ITEM_LABEL: &str = "Research…";
/// The event that asks the panel to open its research composer.
pub const RESEARCH_COMPOSE_EVENT: &str = "panel:research_compose";

/// The installed last-trim item, kept so [`note_trim`] can rewrite its words
/// without rebuilding the menu. The item's own text is the record — there is no
/// second copy of the state to keep in step, and nothing to persist.
static LAST_TRIM_ITEM: std::sync::OnceLock<MenuItem<tauri::Wry>> = std::sync::OnceLock::new();

/// The installed forget-today item, kept so [`refresh_forget_line`] can rewrite
/// its words and its enabled state as the day fills without rebuilding the menu.
static FORGET_ITEM: std::sync::OnceLock<MenuItem<tauri::Wry>> = std::sync::OnceLock::new();

/// The id of the live-context row (R3 of `docs/prd/live-companion.md`). Its own
/// id like every other record line: the tray is the surface that says whether
/// the app is watching the screen, so the answer cannot be written over by a
/// trim report or sit behind a settings window.
pub const LIVE_ITEM_ID: &str = "live_context";

/// The installed live-context row, kept so [`refresh_live_line`] can rewrite its
/// words when the switch or the pause moves without rebuilding the menu.
static LIVE_ITEM: std::sync::OnceLock<MenuItem<tauri::Wry>> = std::sync::OnceLock::new();
/// The installed Research… item, kept so [`refresh_research_item`] can disable
/// it while a research job runs and re-enable it when the job settles.
static RESEARCH_ITEM: std::sync::OnceLock<MenuItem<tauri::Wry>> = std::sync::OnceLock::new();

/// Whether the tray Research… item can open the composer: never while a
/// research job is already running, so a second job cannot start over it.
fn research_item_enabled(research_active: bool) -> bool {
    !research_active
}

/// What choosing Research… asks the app to do: show the full panel and emit
/// [`RESEARCH_COMPOSE_EVENT`]. It never starts a job — the composer's submit
/// is the only path to `research_start`. `None` while a job is running, the
/// same condition that disables the menu item.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ResearchMenuRoute {
    pub mode: &'static str,
    pub event: &'static str,
}

fn research_menu_route(research_active: bool) -> Option<ResearchMenuRoute> {
    if research_active {
        None
    } else {
        Some(ResearchMenuRoute {
            mode: "panel",
            event: RESEARCH_COMPOSE_EVENT,
        })
    }
}

/// Runs the two side effects of a Research… click through injectable sinks so
/// the menu arm and its R1 test share one path: switch the panel to the route's
/// mode, then emit the route's event.
fn run_research_menu_route(
    research_active: bool,
    mut show_mode: impl FnMut(&'static str),
    mut emit_event: impl FnMut(&'static str),
) {
    if let Some(route) = research_menu_route(research_active) {
        show_mode(route.mode);
        emit_event(route.event);
    }
}

/// Disables or re-enables the Research… item as a research job starts and
/// settles, on the main thread like every other tray write.
pub fn refresh_research_item(app: &tauri::AppHandle, research_active: bool) {
    let enabled = research_item_enabled(research_active);
    let runner = app.clone();
    let _ = runner.run_on_main_thread(move || {
        let Some(item) = RESEARCH_ITEM.get() else {
            eprintln!("ruoxi: research item skipped: tray menu not installed");
            return;
        };
        if let Err(e) = item.set_enabled(enabled) {
            eprintln!("ruoxi: research item state failed: {e}");
        }
    });
}
/// The one meeting control: "Start Meeting" while idle, "Stop Meeting" while a
/// call records. Rewritten in place by [`refresh_meeting_line`].
static MEETING_ITEM: std::sync::OnceLock<MenuItem<tauri::Wry>> = std::sync::OnceLock::new();
/// The watch mark's line, rewritten in place as a watch starts and stops.
static WATCH_MARK_ITEM: std::sync::OnceLock<MenuItem<tauri::Wry>> = std::sync::OnceLock::new();
/// The watch stop control, enabled only while a window is watched.
static WATCH_STOP_ITEM: std::sync::OnceLock<MenuItem<tauri::Wry>> = std::sync::OnceLock::new();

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

/// Defensive fallback when the half-open day-range invariant is ever broken:
/// one minute, not one millisecond, so the refresher waits instead of waking
/// roughly twice a second.
const ROLLOVER_FALLBACK_MS: u64 = 60_000;

/// Milliseconds from `now_ms` until the next local midnight — the instant the
/// tray's forget line starts naming a different day. Pure so a test can pin
/// the boundary in any offset; never zero, so a scheduler cannot spin.
pub(crate) fn ms_until_next_local_day(now_ms: u64, offset_secs: i64) -> u64 {
    let day = capture_store::local_day(now_ms, offset_secs);
    let remaining = day.end_ms.saturating_sub(now_ms as i64);
    if remaining <= 0 {
        ROLLOVER_FALLBACK_MS
    } else {
        remaining as u64
    }
}

/// The longest the rollover thread sleeps before re-reading the clock and the
/// machine's offset. Capping the wait means a timezone or offset change
/// mid-wait is seen within five minutes instead of pinning the old boundary
/// for up to a day.
const ROLLOVER_RECHECK_MS: u64 = 5 * 60 * 1000;
/// A short margin after the boundary so the next iteration reads a clock that
/// has actually crossed local midnight.
const ROLLOVER_MARGIN_MS: u64 = 500;

/// How long one cycle of the rollover thread sleeps before it re-derives the
/// next local boundary. Capped at [`ROLLOVER_RECHECK_MS`] so the offset is
/// re-read at least every five minutes, with the crossing margin only applied
/// when the boundary itself is inside that window.
pub(crate) fn rollover_wait_ms(now_ms: u64, offset_secs: i64) -> u64 {
    ms_until_next_local_day(now_ms, offset_secs)
        .saturating_add(ROLLOVER_MARGIN_MS)
        .min(ROLLOVER_RECHECK_MS)
}

/// Keeps the forget line true across midnight: a tray that runs for weeks
/// would otherwise keep yesterday's count and enabled state, and a click would
/// forget a day it never named. Re-reads the day and offset at least every
/// five minutes, refreshes when either changes (a local midnight or a
/// timezone change mid-wait), and repeats for the life of the process.
pub fn spawn_day_rollover_refresh(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        let mut shown = {
            let now = capture_store::now_ms();
            let offset = capture_store::local_utc_offset_secs();
            (capture_store::local_day(now, offset).day, offset)
        };
        loop {
            let now = capture_store::now_ms();
            let offset = capture_store::local_utc_offset_secs();
            let today = (capture_store::local_day(now, offset).day, offset);
            if today != shown {
                refresh_forget_line(&app);
                shown = today;
            }
            std::thread::sleep(std::time::Duration::from_millis(rollover_wait_ms(
                now, offset,
            )));
        }
    });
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
        LiveMark::LowPower => "Live Context: Low Power".to_string(),
        LiveMark::DisplayAsleep => "Live Context: Display Asleep".to_string(),
        LiveMark::Waiting => "Live Context: Waiting for a Frame".to_string(),
        LiveMark::Watch { .. } => format!("Live Context: {}", mark.label()),
    }
}

/// Re-derives the tray icon from persisted settings (paused wins over idle;
/// the offline kill-switch is carried in words, not in the glyph).
pub fn refresh_icon(app: &tauri::AppHandle) {
    let current = settings::load(app);
    apply_variant(app, state_variant(current.pause_captures));
    // The row reads the one buffer the app holds, not a throwaway empty one:
    // a running pump's Watch mark is the truth, and refreshing the icon must
    // not clobber it back to Waiting (PR #140 review finding 2).
    crate::live_context::sync_settings(&current);
    let mark = crate::live_context::shared_mark();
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

/// The words [`note_trim`] should write for an insert's report: a report
/// carrying ids rewrites the line, while an empty one (this capture trimmed
/// nothing) leaves the session's earlier report standing instead of claiming
/// nothing was ever trimmed.
fn trim_update(trimmed: &Trimmed) -> Option<String> {
    if trimmed.capture_ids.is_empty() {
        return None;
    }
    Some(trim_label(trimmed))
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
    let Some(label) = trim_update(trimmed) else {
        return;
    };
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

/// The forget-today line's words and enabled state for the store at `root`,
/// read through the same `today_count` a capture insert counts with. Kept free
/// of Tauri so a test can hold a delete from another surface to the line it
/// leaves behind. A failed count falls back to zero — the empty-day label,
/// disabled — so a broken count cannot arm the destructive control.
pub(crate) fn forget_line_at(root: &std::path::Path) -> (String, bool) {
    let count = match crate::capture_store::today_count(root) {
        Ok(count) => count,
        Err(e) => {
            eprintln!("ruoxi: today's count failed: {e}");
            0
        }
    };
    (forget_label(count), forget_enabled(count))
}

/// Rewrites the forget-today line from the store: the title names today's
/// count and the line is live only while that count is above zero.
///
/// Called wherever a capture lands or a capture leaves the store, because a
/// count read once at install goes stale the moment the day fills or empties —
/// a line promising three captures while seven sit behind it, or seven while
/// none do, is the same lie as a delete that takes the wrong day. The store
/// root is resolved here (the tray's own handle) and the menu is written on the
/// main thread like [`note_trim`]; a missing app data dir or a failed menu write
/// is logged and the previous words stay, while a failed count installs the
/// disabled empty-day line.
pub fn refresh_forget_line(app: &tauri::AppHandle) {
    use tauri::Manager;
    let root = match app.path().app_data_dir() {
        Ok(root) => root,
        Err(e) => {
            eprintln!("ruoxi: today's count skipped: app data dir unavailable: {e}");
            return;
        }
    };
    let (label, enabled) = forget_line_at(&root);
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

/// Rewrites the tray's watch mark and stop control from the watcher's own
/// state: while a watch runs the mark names its window and the stop control is
/// live; stopped, the mark says so and the control is disabled. Called by the
/// watch lifecycle and by the tray's stop click, so the visible state never
/// disagrees with whether a stream is actually running.
pub fn refresh_watch_lines(app: &tauri::AppHandle) {
    let target = crate::watcher::watching_target();
    let (mark, stop_enabled) = crate::watcher::watch_tray_lines(target.as_ref());
    let runner = app.clone();
    let _ = runner.run_on_main_thread(move || {
        if let Some(item) = WATCH_MARK_ITEM.get() {
            if let Err(e) = item.set_text(mark) {
                eprintln!("ruoxi: watch mark text failed: {e}");
            }
        }
        if let Some(item) = WATCH_STOP_ITEM.get() {
            if let Err(e) = item.set_enabled(stop_enabled) {
                eprintln!("ruoxi: watch stop state failed: {e}");
            }
        }
    });
}

/// Writes the meeting line for a match the user's own switches are holding back
/// (R4): the line names the meeting and which of the two stopped it, and the
/// tooltip says the same, so a prompt that never appeared is still stated
/// somewhere the user can read.
///
/// Written on the main thread like [`note_trim`]; a failure is logged and the
/// previous words stay. [`refresh_meeting_line`] puts the action back the moment
/// the switches go back, because a held line left on the menu would offer a
/// meeting that is no longer being seen.
pub fn note_meeting_hold(app: &tauri::AppHandle, line: &str) {
    let label = line.to_string();
    let tooltip = line.to_string();
    let runner = app.clone();
    let handle = app.clone();
    let _ = runner.run_on_main_thread(move || {
        let Some(item) = MEETING_ITEM.get() else {
            eprintln!("ruoxi: meeting hold skipped: tray menu not installed");
            return;
        };
        if let Err(e) = item.set_text(label) {
            eprintln!("ruoxi: meeting hold text failed: {e}");
        }
        say(&handle, &tooltip);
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
    let show_panel = MenuItem::with_id(app, "show_panel", "Show Result Panel", true, None::<&str>)?;
    // R1: the tray door into the existing research job. Disabled only while a
    // job is running; refresh_research_item keeps it in step with the shell.
    let research = MenuItem::with_id(
        app,
        RESEARCH_ITEM_ID,
        RESEARCH_ITEM_LABEL,
        research_item_enabled(crate::supervisor::research_is_active()),
        None::<&str>,
    )?;
    let _ = RESEARCH_ITEM.set(research.clone());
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
    // R6: a watch is visible while it runs and can be stopped from here.
    let watch_mark = MenuItem::with_id(
        app,
        WATCH_MARK_ITEM_ID,
        "Not Watching",
        false,
        None::<&str>,
    )?;
    let _ = WATCH_MARK_ITEM.set(watch_mark.clone());
    let watch_stop = MenuItem::with_id(
        app,
        WATCH_STOP_ITEM_ID,
        "Stop Watching",
        false,
        None::<&str>,
    )?;
    let _ = WATCH_STOP_ITEM.set(watch_stop.clone());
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
    // R3: what the tray says about live context, read from the one buffer the
    // app holds after the settings that just loaded were folded into it — off
    // on a fresh profile, paused under `pause_captures`, and the window it is
    // holding once the pump has filled it.
    crate::live_context::sync_settings(&current);
    let current_live = crate::live_context::shared_mark();
    // The tray is where "is it watching me?" is answered. A record line, not a
    // control — the switch is the person's, in settings — installed with the
    // state the settings describe and rewritten in place as it changes.
    let live = MenuItem::with_id(
        app,
        LIVE_ITEM_ID,
        live_label(&current_live),
        false,
        None::<&str>,
    )?;
    // Registered before the menu is built, so a switch or a pause moved while
    // the app is starting still has a row to rewrite.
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
            &research,
            &capture_region,
            &capture_window,
            &capture_fullscreen,
            &watch_mark,
            &watch_stop,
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
            RESEARCH_ITEM_ID => {
                run_research_menu_route(
                    crate::supervisor::research_is_active(),
                    |mode| crate::panel::show_in_mode(app, mode),
                    |event| {
                        if let Err(e) = app.emit(event, serde_json::json!({})) {
                            eprintln!("ruoxi: research compose emit failed: {e}");
                        }
                    },
                );
            }
            "capture_region" => send_intent(&intents, hotkeys::CaptureIntent::Region),
            "capture_window" => send_intent(&intents, hotkeys::CaptureIntent::Window),
            "capture_fullscreen" => send_intent(&intents, hotkeys::CaptureIntent::Fullscreen),
            WATCH_STOP_ITEM_ID => {
                let _ = crate::watcher::stop_watching(app);
            }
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
            "show_settings" => crate::settings::show(app),
            "open_timeline" => crate::timeline::show(app),
            "pause_captures" => {
                match settings::update(app, |s| {
                    s.pause_captures = !s.pause_captures;
                    s.clone()
                }) {
                    Ok(s) => {
                        let _ = app.emit("settings:changed", &s);
                    }
                    Err(e) => eprintln!("ruoxi: failed to persist settings: {e}"),
                }
                refresh_icon(app);
            }
            "offline_mode" => {
                match settings::update(app, |s| {
                    s.offline = !s.offline;
                    s.clone()
                }) {
                    Ok(s) => {
                        let _ = app.emit("settings:changed", &s);
                    }
                    Err(e) => eprintln!("ruoxi: failed to persist settings: {e}"),
                }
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
    fn research_menu_item_opens_the_panel_composer() {
        // R1 of `docs/prd/research-entry-point.md`: the tray's Research… item
        // opens the full panel and asks for the composer, never starts a job.
        assert_eq!(RESEARCH_ITEM_ID, "start_research");
        assert_eq!(RESEARCH_ITEM_LABEL, "Research…");
        assert_ne!(RESEARCH_ITEM_ID, MEETING_ITEM_ID);
        assert!(research_item_enabled(false));
        let route = research_menu_route(false).expect("idle click routes to the composer");
        assert_eq!(route.mode, "panel", "the composer opens in the full panel, not the mini mark");
        assert_eq!(route.event, "panel:research_compose");
        assert_ne!(route.event, "research.start", "choosing Research… never starts a job");

        // While a research job runs the item is disabled and a click routes
        // nowhere, so a second job cannot start over the running one.
        assert!(!research_item_enabled(true));
        assert_eq!(research_menu_route(true), None);

        // Exercise the menu arm's own routing seam, not only the pure struct:
        // an idle click shows the full panel and emits the composer event.
        let mut shown = Vec::new();
        let mut emitted = Vec::new();
        run_research_menu_route(false, |mode| shown.push(mode), |event| emitted.push(event));
        assert_eq!(shown, vec!["panel"]);
        assert_eq!(emitted, vec!["panel:research_compose"]);

        let mut shown_running = Vec::new();
        let mut emitted_running = Vec::new();
        run_research_menu_route(
            true,
            |mode| shown_running.push(mode),
            |event| emitted_running.push(event),
        );
        assert!(shown_running.is_empty(), "a running job routes no panel show");
        assert!(emitted_running.is_empty(), "a running job emits no composer event");
    }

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
            "Live Context: Low Power",
            "R4: the tray says why the feed stopped, not merely that it did"
        );
        assert_eq!(
            live_label(&LiveMark::DisplayAsleep),
            "Live Context: Display Asleep",
            "R4: a sleeping display is its own reason"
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
    fn the_forget_line_refreshes_when_the_local_day_rolls_over() {
        // An always-running tray line left on screen overnight would keep
        // yesterday's count and enabled state, then click into a new day with
        // nothing in it. The refresher sleeps until this boundary, never zero
        // (which would spin) and never negative (which would panic).
        const JAKARTA: i64 = 25_200;
        let day = crate::capture_store::local_day(1_758_132_000_000, JAKARTA);
        assert_eq!(
            ms_until_next_local_day(day.end_ms as u64 - 1_000, JAKARTA),
            1_000,
            "one second before local midnight waits one second"
        );
        assert_eq!(
            ms_until_next_local_day(day.end_ms as u64, JAKARTA),
            86_400_000,
            "at the boundary the wait is the whole next day, never zero"
        );
        const NEW_YORK: i64 = -18_000;
        let ny = crate::capture_store::local_day(1_758_132_000_000, NEW_YORK);
        assert_eq!(
            ms_until_next_local_day(ny.start_ms as u64, NEW_YORK),
            86_400_000,
            "the boundary follows the machine's own offset, not UTC"
        );

        // The loop re-reads the clock and the offset at least every five
        // minutes, so a timezone change mid-wait cannot pin the old boundary
        // for a day; only a boundary inside that window gets the crossing
        // margin added.
        assert_eq!(
            rollover_wait_ms(day.end_ms as u64 - 1_000, JAKARTA),
            1_500,
            "a second before midnight sleeps through the boundary plus the margin"
        );
        assert_eq!(
            rollover_wait_ms(day.end_ms as u64 - 500, JAKARTA),
            1_000,
            "the margin keeps the sleep above zero at the boundary"
        );
        let midday = day.start_ms as u64 + 12 * 60 * 60 * 1_000;
        assert_eq!(
            rollover_wait_ms(midday, JAKARTA),
            ROLLOVER_RECHECK_MS,
            "midday sleeps one recheck window, not the rest of the day"
        );
        let ny_midday = ny.start_ms as u64 + 12 * 60 * 60 * 1_000;
        assert_eq!(
            rollover_wait_ms(ny_midday, NEW_YORK),
            ROLLOVER_RECHECK_MS,
            "a different offset also stays capped until its own boundary nears"
        );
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
    fn a_capture_that_trims_nothing_keeps_the_last_trim_line() {
        // An insert that trims nothing must not overwrite the session's last
        // report with "No captures trimmed this session".
        assert_eq!(trim_update(&Trimmed::default()), None);
        assert_eq!(
            trim_update(&trimmed(&["cap_a"], 8 * 1024 * 1024)),
            Some("Last trim — 1 capture · 8.0 MB".to_string())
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
