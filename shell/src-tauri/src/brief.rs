//! The daily brief card (F-12, J6): what the app already knows about
//! yesterday, handed over on the first tray click.
//!
//! The card's shape is fixed by `DESIGN.md:513` — one greeting line, one brief
//! line, at most three memory highlights — because it is read in one glance.
//! The brain returns text, and text arrives with whatever the model felt like
//! producing: paragraphs, a fourth highlight, nothing at all on a thin day.
//! Shaping it here, at the boundary, means every surface that renders a card
//! gets the designed one and no renderer has to defend against a model: each
//! of the three fields is reduced to one line, and a highlight with nothing
//! readable in it is not drawn at all.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager};
use serde_json::{json, Value};

use crate::brain::BrainLink;
use crate::memory::MemoryStore;

/// The most memory highlights the design gives the card (`DESIGN.md:513`).
pub const MAX_HIGHLIGHTS: usize = 3;

/// What the one line says when yesterday left nothing in the digest. A thin
/// day is the normal case for a new user, not a failure: the card is still
/// shown, so this line has to be a sentence rather than an empty string. It
/// reports on yesterday, because that is the day the card is about.
const QUIET_DAY: &str = "Nothing in memory from yesterday — a quiet day.";

/// The greeting when the model sent none. The card never opens on a blank
/// line, and the design's companion voice is one word, not an explainer.
const DEFAULT_GREETING: &str = "Hello.";

/// One thing worth remembering from yesterday, as the card shows it. `id` is
/// the memory entry's own id, so a highlight can always be traced back to the
/// store it came from (RFC-0006:130-135, the false-grounding guard).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefHighlight {
    pub id: String,
    pub text: String,
}

/// One day's brief, in the shape the design draws: greeting, line, highlights.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BriefCard {
    pub greeting: String,
    pub line: String,
    pub highlights: Vec<BriefHighlight>,
}

impl BriefCard {
    /// Shapes the brain's answer into the designed card.
    ///
    /// A greeting, a line, or a highlight that arrived as paragraphs keeps
    /// its first non-empty line, so a wrapped answer cannot push the card past
    /// one glance. A highlight with no readable text is dropped instead of
    /// drawn as a blank row, and only then is the list capped at three, so an
    /// unreadable highlight does not cost the card one it could have shown.
    /// An answer with nothing in it still produces the card, on the day's
    /// quiet line, because "nothing happened" is information the user came to
    /// the tray for.
    pub fn from_answer(greeting: &str, line: &str, highlights: Vec<BriefHighlight>) -> Self {
        Self {
            greeting: one_line(greeting).unwrap_or_else(|| DEFAULT_GREETING.to_string()),
            line: one_line(line).unwrap_or_else(|| QUIET_DAY.to_string()),
            highlights: highlights
                .into_iter()
                .filter_map(|highlight| {
                    one_line(&highlight.text).map(|text| BriefHighlight {
                        id: highlight.id,
                        text,
                    })
                })
                .take(MAX_HIGHLIGHTS)
                .collect(),
        }
    }

    /// Shapes the brain's answer into the designed card, keeping only the
    /// highlights `material` can ground.
    ///
    /// A highlight whose id the material never returned is dropped *before*
    /// the card is built, so the cap counts rows the store can vouch for and
    /// an invented id never costs the card one it could have shown. What is
    /// left is shaped by [`BriefCard::from_answer`], which keeps the designed
    /// one-greeting/one-line/three-highlight form and still builds the card on
    /// a day with nothing to show.
    pub fn from_material(
        material: &BriefMaterial,
        greeting: &str,
        line: &str,
        highlights: Vec<BriefHighlight>,
    ) -> Self {
        let known = material.known_ids();
        Self::from_answer(
            greeting,
            line,
            highlights
                .into_iter()
                .filter(|highlight| known.iter().any(|id| *id == highlight.id))
                .collect(),
        )
    }
}

/// What the brief was built from: the material the brain was given — the
/// digest and the memory hits sent with the request.
///
/// The false-grounding guard (`RFC-0006:130-135`) is the one an answer's
/// citations get: a highlight is only shown when its id came from the material
/// the model was handed. A model that returns an id it was never given has
/// invented a memory, and the card would be showing something the store does
/// not hold.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BriefMaterial {
    /// Yesterday's digest, as `memory.digest` writes it.
    pub digest: String,
    /// The search hits sent with the request — the rows the model may cite.
    pub hits: Vec<BriefHighlight>,
}

impl BriefMaterial {
    pub fn new(digest: impl Into<String>, hits: Vec<BriefHighlight>) -> Self {
        Self {
            digest: digest.into(),
            hits,
        }
    }

    /// Every memory id this material can ground a highlight with: the ids of
    /// the hits that were sent.
    ///
    /// The digest grounds none of them. It is prose — its lines are note
    /// titles and tags, never ids (`memory.rs`, `refresh_digest`) — which is
    /// why the brain is told to carry a *hit's* id verbatim. An id that is in
    /// neither the digest nor the hits was invented, and a row that names it
    /// is dropped before the card is built.
    pub fn known_ids(&self) -> Vec<String> {
        self.hits.iter().map(|hit| hit.id.clone()).collect()
    }
}

/// The first non-empty line of `raw`, trimmed — or nothing when it has none.
fn one_line(raw: &str) -> Option<String> {
    raw.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_string)
}

/// One day's card on disk, keyed by the local calendar day it belongs to.
///
/// `RFC-0006:143-145` caches the brief "generated at most once per day": a
/// tray click is a gesture, not a billing event, so a second open on the same
/// day must not reach the model again. The key is the day the person lives in,
/// not the UTC date — the card is about "yesterday" as they count it, and a
/// UTC key would hand them a new card at 07:00 in Jakarta.
///
/// The root is the memory directory (`app_data/memory`), so the card is kept
/// with the material it was built from and a day's file is one `rm` away.
pub struct BriefCache {
    dir: PathBuf,
}

impl BriefCache {
    /// A cache under `<memory root>/brief/`; an existing root is not required,
    /// because the first day's write creates it.
    pub fn at(memory_root: &Path) -> Self {
        Self {
            dir: memory_root.join("brief"),
        }
    }

    /// The card stored for `day`, if that day has one that reads back as a
    /// card. A missing or corrupt file is a miss, never an error: a cache that
    /// cannot answer is the same as no cache, and the open should generate.
    pub fn cached(&self, day: &str) -> Option<BriefCard> {
        let raw = std::fs::read_to_string(self.day_path(day)?).ok()?;
        serde_json::from_str(&raw).ok()
    }

    /// Stores `day`'s card, replacing the file an earlier pass left. The day
    /// is validated before it becomes a path, so a caller cannot name a file
    /// outside the cache directory.
    pub fn remember(&self, day: &str, card: &BriefCard) -> Result<(), String> {
        let path = self
            .day_path(day)
            .ok_or_else(|| format!("not a calendar day: {day}"))?;
        std::fs::create_dir_all(&self.dir).map_err(|e| format!("brief cache dir: {e}"))?;
        let body = serde_json::to_string(card).map_err(|e| format!("brief cache: {e}"))?;
        std::fs::write(path, body).map_err(|e| format!("brief cache write: {e}"))
    }

    fn day_path(&self, day: &str) -> Option<PathBuf> {
        let shaped = day.len() == 10
            && day.bytes().enumerate().all(|(index, byte)| match index {
                4 | 7 => byte == b'-',
                _ => byte.is_ascii_digit(),
            });
        shaped.then(|| self.dir.join(format!("{day}.json")))
    }
}

/// The card for `day`: the cached one when that day has it, otherwise the one
/// `generate` makes — the `session.brief` request — stored for the rest of the
/// day so no later open sends a second.
///
/// A failed `generate` propagates and caches nothing, so an attempt that could
/// not run does not spend the day (R3). A cache write that fails is reported
/// but does not deny the card that was just made: the user still gets what
/// they clicked for, and the next open generates again rather than showing an
/// error where a card belongs.
pub fn card_for_day<F>(cache: &BriefCache, day: &str, generate: F) -> Result<BriefCard, String>
where
    F: FnOnce() -> Result<BriefCard, String>,
{
    if let Some(card) = cache.cached(day) {
        return Ok(card);
    }
    let card = generate()?;
    if let Err(error) = cache.remember(day, &card) {
        eprintln!("ruoxi: brief not cached: {error}");
    }
    Ok(card)
}

/// The first tray item's title, before any reason qualifies it.
pub const TRAY_ITEM: &str = "Daily brief";

/// Why an open produced no card, in the words the tray item shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BriefSkip {
    /// Offline mode is on: the product promised zero network (`RFC-0009`).
    Offline,
    /// Offline mode is off, but the brain is not online — the supervisor is
    /// still starting it, or a request failed at the moment of the open.
    BrainOffline,
}

impl BriefSkip {
    /// The reason as the tray item reads it.
    pub fn reason(self) -> &'static str {
        match self {
            BriefSkip::Offline => "offline",
            BriefSkip::BrainOffline => "brain offline",
        }
    }
}

/// What one open of the brief produced: a card to show, or the reason there
/// is none right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BriefOpen {
    Card(BriefCard),
    Skipped(BriefSkip),
}

impl BriefOpen {
    /// The first tray item's text for this open. A skipped open says why
    /// instead of pretending the item is a working door: the tray stays useful
    /// (`RFC-0007:140`), and a person can tell an unavailable brief from an
    /// empty one without clicking.
    pub fn tray_label(&self) -> String {
        match self {
            BriefOpen::Card(_) => TRAY_ITEM.to_string(),
            BriefOpen::Skipped(skip) => format!("{TRAY_ITEM} — {}", skip.reason()),
        }
    }
}

/// The tray item's words before any open. Offline mode is known at install
/// time, so the first line can be honest immediately instead of promising a
/// card it cannot fetch.
pub fn tray_title(offline: bool) -> String {
    if offline {
        format!("{TRAY_ITEM} — {}", BriefSkip::Offline.reason())
    } else {
        TRAY_ITEM.to_string()
    }
}

/// Opens the brief for `day`, generating only when it can and only when the
/// day has not already paid for a card.
///
/// A card already cached for today is served whatever the network is doing:
/// reading it costs nothing and the day is already paid for. Only generation
/// is gated — offline mode means zero network (`RFC-0009`), and a brain that
/// is not online cannot answer — so an open that cannot generate returns the
/// reason and writes nothing. The day is left unspent for the first open that
/// can, which is the whole point: an attempt that could not have run must not
/// cost the one model call the day is allowed (`RFC-0006:143-145`).
///
/// `generate` is the `session.brief` request. A request that fails at the
/// moment of the call is reported the same way as a brain that is not online:
/// no card, nothing cached, the reason on the tray item.
pub fn open_brief<F>(
    cache: &BriefCache,
    day: &str,
    offline: bool,
    brain_online: bool,
    generate: F,
) -> BriefOpen
where
    F: FnOnce() -> Result<BriefCard, String>,
{
    if let Some(card) = cache.cached(day) {
        return BriefOpen::Card(card);
    }
    if offline {
        return BriefOpen::Skipped(BriefSkip::Offline);
    }
    if !brain_online {
        return BriefOpen::Skipped(BriefSkip::BrainOffline);
    }
    match card_for_day(cache, day, generate) {
        Ok(card) => BriefOpen::Card(card),
        Err(error) => {
            eprintln!("ruoxi: brief skipped: {error}");
            BriefOpen::Skipped(BriefSkip::BrainOffline)
        }
    }
}

/// The local calendar day one instant falls in, as `YYYY-MM-DD`.
///
/// The offset is an argument for the same reason `capture_store::local_day`
/// takes one: a test and the caller cannot disagree about what "today" means.
/// The shell reads it once from the clock (`local_utc_offset_secs`).
pub fn local_day_name(ts_ms: u64, offset_secs: i64) -> String {
    crate::capture_store::local_day(ts_ms, offset_secs).day
}

// ---- the tray's door and the card's window (R6) -----------------------------

/// The tray item's id. It is the menu's first line, above the panel's own
/// (`DESIGN.md:275`, `:410`), and its own id because a click on it opens the
/// brief and nothing else.
pub const BRIEF_ITEM_ID: &str = "daily_brief";

/// The window's label. One window for the card: Tauri keys a window by its
/// label, so a second open raises the card already on screen instead of
/// stacking a second copy of the same day.
pub const BRIEF_LABEL: &str = "brief";

/// The view the window loads — the card, as the shipping UI draws it
/// (`shell/ui/src/components/brief/DailyBrief.tsx`).
pub const BRIEF_VIEW: &str = "index.html?view=brief";

/// The card's window, as the design fixes it: the surface, radius and shadow
/// are `DESIGN.md:248-255` (the `daily-brief` token block) and the z-order is
/// `:410` (`ptt-pill < daily-brief < panel < capture-overlay`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BriefWindow {
    pub label: &'static str,
    pub url: &'static str,
    /// `{spacing.panel-w}`: the card is the panel's width, so the brief and the
    /// answer read as one column.
    pub width: f64,
    /// A greeting, one line and three highlights at their drawn heights, with
    /// room for the shadow the card carries.
    pub height: f64,
    pub always_on_top: bool,
    /// The panel joins a full-screen app's Space; a card opened from the tray
    /// must do the same, or it arrives behind the app the person is in.
    pub joins_fullscreen_spaces: bool,
    /// False: the card is read and dismissed, so it never takes the keyboard
    /// from the work it talks about.
    pub takes_focus: bool,
}

pub const BRIEF_WINDOW: BriefWindow = BriefWindow {
    label: BRIEF_LABEL,
    url: BRIEF_VIEW,
    width: 400.0,
    height: 248.0,
    always_on_top: true,
    joins_fullscreen_spaces: true,
    takes_focus: false,
};

/// The card the open window shows. The window may finish loading after the
/// card is ready (a cached day) or before it (a generated one), so the value is
/// kept here as well as emitted: the view reads it on mount and the event
/// covers a window that is already open.
static CARD: Mutex<Option<BriefCard>> = Mutex::new(None);

/// The card the window should show, for the view's first read.
#[tauri::command]
pub fn brief_state() -> Result<Option<BriefCard>, String> {
    Ok(CARD.lock().map_err(|e| e.to_string())?.clone())
}

/// The `session.brief` params: the material the card may be built from, in the
/// shape the sidecar reads (`src/app/interfaces/sidecar/server.py:482-503`).
pub fn brief_params(material: &BriefMaterial) -> Value {
    json!({
        "digest": material.digest,
        "hits": material
            .hits
            .iter()
            .map(|hit| json!({ "id": hit.id, "snippet": hit.text }))
            .collect::<Vec<_>>(),
    })
}

/// The card in the sidecar's answer, or the reason there is none.
///
/// A skipped answer is an error here, not an empty card: `RFC-0007:140` makes a
/// brief that cannot run a silent skip, so the open reports the tray reason and
/// caches nothing. Everything else is shaped by
/// [`BriefCard::from_material`], which drops a highlight the material cannot
/// ground (R5) before it counts the cap.
pub fn card_from_answer(answer: &Value, material: &BriefMaterial) -> Result<BriefCard, String> {
    if let Some(skip) = answer.get("skipped").and_then(Value::as_str) {
        return Err(format!("brief skipped: {skip}"));
    }
    let text = |key: &str| {
        answer
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
    };
    let highlights = answer
        .get("highlights")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    Some(BriefHighlight {
                        id: row.get("id")?.as_str()?.to_string(),
                        text: row.get("text")?.as_str()?.to_string(),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    Ok(BriefCard::from_material(
        material,
        text("greeting"),
        text("line"),
        highlights,
    ))
}

/// One click of the tray item (R6): today's card, in the window the design
/// gives it, from the cache or from the brain.
///
/// A cached day is drawn at once, whatever the network is doing (R2). A day
/// that still has to be generated opens the window on the click — the gesture
/// has an answer immediately — and the card arrives through `brief:card` when
/// the brain answers; an open that could not run hides the window again and
/// puts its reason on the tray item (R3).
pub fn open(app: &tauri::AppHandle) -> Result<(), String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("data dir: {e}"))?;
    let store = MemoryStore::open(&dir)?;
    let cache = BriefCache::at(store.root());
    let now = crate::capture_store::now_ms();
    let offset = crate::capture_store::local_utc_offset_secs();
    let day = local_day_name(now, offset);
    let offline = crate::settings::load(app).offline;

    if let Some(card) = cache.cached(&day) {
        show(app, card);
        return Ok(());
    }
    if offline {
        // Nothing is asked and nothing is written: the day is not spent by a
        // click that could not have produced anything (`RFC-0009`).
        note(app, BriefOpen::Skipped(BriefSkip::Offline));
        return Ok(());
    }

    let link = app.state::<BrainLink>().inner().clone();
    show_window(app);
    let handle = app.clone();
    std::thread::spawn(move || {
        let open = open_brief(&cache, &day, offline, link.is_online(), || {
            let material = material_for(&store, now, offset)?;
            let answer = link.rpc("session.brief", brief_params(&material))?;
            card_from_answer(&answer, &material)
        });
        match open {
            BriefOpen::Card(card) => show(&handle, card),
            BriefOpen::Skipped(skip) => {
                hide(&handle);
                note(&handle, BriefOpen::Skipped(skip));
            }
        }
    });
    Ok(())
}

/// The tray item's words for this open, written where the click came from.
fn note(app: &tauri::AppHandle, open: BriefOpen) {
    crate::tray::note_brief(app, open.tray_label());
}

/// What the card was built from: yesterday's digest and the day's own diary
/// entries, whose ids are the rows the model may cite.
///
/// Yesterday is a *local* day — the day the person counts, not the UTC day —
/// because the cache is keyed the same way and the card is about their
/// yesterday. The entries are bounded above as well as below, so a brief asked
/// for at 08:00 does not describe the morning the person is living through.
fn material_for(store: &MemoryStore, now_ms: u64, offset_secs: i64) -> Result<BriefMaterial, String> {
    let yesterday = crate::capture_store::local_day(now_ms.saturating_sub(86_400_000), offset_secs);
    let since = crate::memory::iso_utc(yesterday.start_ms.max(0) as u64);
    let until = crate::memory::iso_utc(yesterday.end_ms.max(0) as u64);
    let hits = store
        .episodic_since(&since, 24)?
        .iter()
        .filter_map(|row| {
            let created = row.get("created")?.as_str()?;
            if created >= until.as_str() {
                return None;
            }
            Some(BriefHighlight {
                id: row.get("id")?.as_str()?.to_string(),
                text: row.get("body")?.as_str()?.to_string(),
            })
        })
        .collect();
    Ok(BriefMaterial::new(store.digest(), hits))
}

/// Shows `card`: the window, raised to the level the design gives it, with the
/// card handed to the view.
pub fn show(app: &tauri::AppHandle, card: BriefCard) {
    if let Ok(mut slot) = CARD.lock() {
        *slot = Some(card.clone());
    }
    if let Some(win) = app.get_webview_window(BRIEF_WINDOW.label) {
        raise(app, &win);
        if let Err(e) = app.emit_to(BRIEF_WINDOW.label, "brief:card", &card) {
            eprintln!("ruoxi: brief card emit failed: {e}");
        }
        note(app, BriefOpen::Card(card));
        return;
    }
    show_window(app);
    if let Err(e) = app.emit_to(BRIEF_WINDOW.label, "brief:card", &card) {
        // The view's first read of `brief_state` still has the card; the event
        // is only the second route to the same value.
        eprintln!("ruoxi: brief card emit failed: {e}");
    }
    note(app, BriefOpen::Card(card));
}

/// Builds the card's window if it is not on screen. The window is built once
/// and re-used: a second click raises the one card rather than stacking.
pub fn show_window(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window(BRIEF_WINDOW.label) {
        raise(app, &win);
        return;
    }
    let built = tauri::WebviewWindowBuilder::new(
        app,
        BRIEF_WINDOW.label,
        tauri::WebviewUrl::App(BRIEF_WINDOW.url.into()),
    )
    .title("Ruoxi — today's brief")
    .inner_size(BRIEF_WINDOW.width, BRIEF_WINDOW.height)
    .resizable(false)
    .decorations(false)
    .transparent(true)
    .always_on_top(BRIEF_WINDOW.always_on_top)
    .skip_taskbar(true)
    .shadow(false)
    .focused(BRIEF_WINDOW.takes_focus)
    .accept_first_mouse(true)
    .visible(true)
    .build();
    match built {
        Ok(win) => {
            if BRIEF_WINDOW.joins_fullscreen_spaces {
                raise(app, &win);
            }
        }
        // No window, no card: a card nobody can read is not a brief.
        Err(e) => eprintln!("ruoxi: brief window failed: {e}"),
    }
}

/// Puts the card's window in its designed place: the level one step below the
/// panel (`panel::window_level`), on every Space including a full-screen app's.
fn raise(app: &tauri::AppHandle, win: &tauri::WebviewWindow) {
    crate::panel::raise_above_fullscreen(
        app,
        win,
        BRIEF_WINDOW.label,
        Some((BRIEF_WINDOW.width, BRIEF_WINDOW.height)),
    );
}

/// Takes the card off the screen without answering it. The window is hidden,
/// not destroyed: the next open re-uses it.
pub fn hide(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window(BRIEF_WINDOW.label) {
        let _ = win.hide();
    }
    if let Ok(mut slot) = CARD.lock() {
        *slot = None;
    }
}

/// Puts the card away — the window's own control and its `Esc`.
#[tauri::command]
pub fn hide_brief(app: tauri::AppHandle) {
    hide(&app);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn highlight(id: &str) -> BriefHighlight {
        BriefHighlight {
            id: id.to_string(),
            text: format!("memory {id}"),
        }
    }

    fn card(line: &str) -> BriefCard {
        BriefCard::from_answer("Morning.", line, Vec::new())
    }

    /// Opens the brief at `ts_ms`: the day comes from the local clock, and
    /// `generate` is the only place a card is made, so `calls` counts the
    /// `session.brief` requests the open would have sent.
    fn open_at(
        cache: &BriefCache,
        ts_ms: u64,
        offset_secs: i64,
        calls: &mut usize,
    ) -> Result<BriefCard, String> {
        let day = local_day_name(ts_ms, offset_secs);
        card_for_day(cache, &day, || {
            *calls += 1;
            Ok(card(&format!("day {}", *calls)))
        })
    }

    #[test]
    fn card_keeps_the_designed_shape() {
        // An ordinary day: one greeting, one line, three highlights, and the
        // model's fourth one does not reach the card.
        let card = BriefCard::from_answer(
            "Morning, Maxxoto.",
            "Yesterday you shipped the tray brief.",
            vec![
                highlight("m1"),
                highlight("m2"),
                highlight("m3"),
                highlight("m4"),
            ],
        );
        assert_eq!(card.greeting, "Morning, Maxxoto.");
        assert_eq!(card.line, "Yesterday you shipped the tray brief.");
        assert_eq!(card.highlights.len(), MAX_HIGHLIGHTS);
        assert_eq!(
            card.highlights[2].id, "m3",
            "the fourth highlight is dropped"
        );

        // A thin day is the normal case, not the edge: an answer with nothing
        // in it at all still produces a card, on the two fallbacks, never a
        // blank surface.
        let thin = BriefCard::from_answer("", "", Vec::new());
        assert_eq!(thin.greeting, DEFAULT_GREETING, "a card always greets");
        assert_eq!(thin.line, QUIET_DAY, "a card always has its one line");
        assert!(thin.highlights.is_empty());

        // The model answers in paragraphs: each field is one line, not many.
        let wrapped = BriefCard::from_answer(
            "Morning.\n\nMaxxoto",
            "You finished the brief.\nThen you slept.",
            vec![
                BriefHighlight {
                    id: "m1".to_string(),
                    text: "wrote brief.rs\n\nand watched it pass".to_string(),
                },
                BriefHighlight {
                    id: "m2".to_string(),
                    text: "   ".to_string(),
                },
            ],
        );
        assert!(
            !wrapped.greeting.contains('\n'),
            "the greeting is one line: {wrapped:?}"
        );
        assert!(
            !wrapped.line.contains('\n'),
            "the brief is one line: {wrapped:?}"
        );
        assert_eq!(
            wrapped.highlights.len(),
            1,
            "an empty highlight is not drawn: {wrapped:?}"
        );
        assert_eq!(
            wrapped.highlights[0].text, "wrote brief.rs",
            "a highlight is one line: {wrapped:?}"
        );
    }

    #[test]
    fn unknown_memory_ids_are_dropped() {
        // The material the brain was given: yesterday's digest and four hits.
        let material = BriefMaterial::new(
            "# Memory digest\n\n## semantic\n\n- shipped the tray brief\n",
            vec![
                highlight("mem_01"),
                highlight("mem_02"),
                highlight("mem_03"),
                highlight("mem_04"),
            ],
        );

        // One highlight per hit, plus an id the material never returned: the
        // invented row is dropped before the card is built, and the cap then
        // counts the rows that were actually grounded rather than the ones the
        // model made up.
        let card = BriefCard::from_material(
            &material,
            "Morning, Maxxoto.",
            "Yesterday you shipped the tray brief.",
            vec![
                highlight("mem_01"),
                highlight("mem_77"),
                highlight("mem_02"),
                highlight("mem_03"),
                highlight("mem_04"),
            ],
        );
        assert_eq!(card.greeting, "Morning, Maxxoto.");
        assert_eq!(card.line, "Yesterday you shipped the tray brief.");
        assert_eq!(
            card.highlights
                .iter()
                .map(|highlight| highlight.id.as_str())
                .collect::<Vec<_>>(),
            vec!["mem_01", "mem_02", "mem_03"],
            "only an id the material returned is drawn, and the cap then applies: {card:?}"
        );

        // A day whose search returned nothing grounds no highlight at all, so
        // a row the model invented is not drawn — the digest is prose and
        // names no id to trace a highlight back to. The card is still a card.
        let no_hits = BriefCard::from_material(
            &BriefMaterial::new("# Memory digest\n\n- a quiet day\n", Vec::new()),
            "",
            "",
            vec![highlight("mem_01")],
        );
        assert!(
            no_hits.highlights.is_empty(),
            "nothing in the material grounds a row: {no_hits:?}"
        );
        assert_eq!(no_hits.greeting, DEFAULT_GREETING);
        assert_eq!(no_hits.line, QUIET_DAY);

        // An answer made entirely of inventions is the same card as an empty
        // one: the day is still shown, with no memory it cannot vouch for.
        let invented = BriefCard::from_material(
            &material,
            "Morning.",
            "A full day.",
            vec![highlight("mem_a"), highlight("mem_b")],
        );
        assert!(invented.highlights.is_empty(), "{invented:?}");
        assert_eq!(invented.line, "A full day.", "the day is still said");
    }

    #[test]
    fn cache_is_per_local_day() {
        // Seven hours east of UTC (Jakarta): the local day the user sees is
        // not the UTC day a naive key would use, so the boundary is testable.
        const OFFSET: i64 = 25_200;
        let dir = tempfile::tempdir().expect("tempdir");
        let cache = BriefCache::at(dir.path());
        let mut calls = 0usize;

        // First open of 2026-12-11 local (23:30 in Jakarta).
        let first = open_at(&cache, 1_797_006_600_000, OFFSET, &mut calls).expect("first open");
        assert_eq!(calls, 1, "the first open of a day generates");
        assert_eq!(first.line, "day 1");
        assert!(
            dir.path().join("brief/2026-12-11.json").is_file(),
            "the day's card is stored under the local day"
        );

        // Second open, fifteen minutes later on the same local day.
        let again = open_at(&cache, 1_797_007_500_000, OFFSET, &mut calls).expect("second open");
        assert_eq!(calls, 1, "a second open of the same day sends no request");
        assert_eq!(again, first, "the cached card is the one the user saw");

        // 00:15 local on 2026-12-12 — a new local day inside the same UTC day.
        let new_day = open_at(&cache, 1_797_009_300_000, OFFSET, &mut calls).expect("new day");
        assert_eq!(calls, 2, "the first open of a new local day generates again");
        assert_eq!(new_day.line, "day 2");

        // 07:30 local on 2026-12-12 — the UTC day has rolled over, the local
        // one has not, so this is still the cached card.
        let after_utc_midnight =
            open_at(&cache, 1_797_035_400_000, OFFSET, &mut calls).expect("same local day");
        assert_eq!(calls, 2, "a UTC day change does not spend a new card");
        assert_eq!(after_utc_midnight, new_day);

        // 00:15 local on 2026-12-13 — the local day rolls into a third card.
        let third = open_at(&cache, 1_797_095_700_000, OFFSET, &mut calls).expect("third day");
        assert_eq!(calls, 3);
        assert_eq!(third.line, "day 3");

        // A request that fails caches nothing, so the day is not spent: the
        // next open on that day generates instead of reading a hole.
        let failed_day = local_day_name(1_796_904_000_000, OFFSET);
        assert_eq!(
            card_for_day(&cache, &failed_day, || Err("brain offline".to_string())),
            Err("brain offline".to_string())
        );
        assert_eq!(cache.cached(&failed_day), None, "a failed open stores nothing");
        let recovered = open_at(&cache, 1_796_904_000_000, OFFSET, &mut calls).expect("retry");
        assert_eq!(calls, 4, "the next open on the same day tries again");
        assert_eq!(recovered.line, "day 4");

        // A cache file that is not a card is a miss, not a crash.
        std::fs::create_dir_all(dir.path().join("brief")).expect("cache dir");
        std::fs::write(dir.path().join("brief/2026-12-09.json"), "not a card")
            .expect("corrupt cache");
        assert_eq!(cache.cached("2026-12-09"), None);
    }

    #[test]
    fn offline_open_does_not_spend_the_day() {
        const OFFSET: i64 = 25_200;
        let dir = tempfile::tempdir().expect("tempdir");
        let cache = BriefCache::at(dir.path());
        // 23:30 in Jakarta on 2026-12-11.
        let day = local_day_name(1_797_006_600_000, OFFSET);
        let mut calls = 0usize;

        // Offline mode: no request, no cache file, and the item says why.
        let offline = open_brief(&cache, &day, true, true, || {
            calls += 1;
            Ok(card("offline"))
        });
        assert_eq!(calls, 0, "offline mode sends no request");
        assert_eq!(offline, BriefOpen::Skipped(BriefSkip::Offline));
        assert_eq!(offline.tray_label(), "Daily brief — offline");
        assert_eq!(
            cache.cached(&day),
            None,
            "an offline open does not spend the day"
        );
        assert!(
            !dir.path().join("brief").exists(),
            "offline mode writes nothing"
        );

        // The brain is not online: the same answer, in its own words.
        let resting = open_brief(&cache, &day, false, false, || {
            calls += 1;
            Ok(card("resting"))
        });
        assert_eq!(calls, 0, "a brain that is not online is not asked");
        assert_eq!(resting, BriefOpen::Skipped(BriefSkip::BrainOffline));
        assert_eq!(resting.tray_label(), "Daily brief — brain offline");
        assert_eq!(cache.cached(&day), None);

        // A request that fails at the moment of the call is the same answer:
        // no card, nothing cached, the day still available.
        let failed = open_brief(&cache, &day, false, true, || {
            calls += 1;
            Err("request timed out".to_string())
        });
        assert_eq!(calls, 1);
        assert_eq!(failed, BriefOpen::Skipped(BriefSkip::BrainOffline));
        assert_eq!(cache.cached(&day), None);

        // The first open once online still generates, and pays for the day.
        let online = open_brief(&cache, &day, false, true, || {
            calls += 1;
            Ok(card("back online"))
        });
        assert_eq!(calls, 2);
        assert_eq!(online, BriefOpen::Card(card("back online")));
        assert_eq!(online.tray_label(), "Daily brief");
        assert!(cache.cached(&day).is_some(), "the online open caches the day");

        // That card is still the day's card when the network goes away: a
        // cache read needs nothing online, and a second request is the one R2
        // removed.
        let again_offline = open_brief(&cache, &day, true, false, || {
            calls += 1;
            Ok(card("unreachable"))
        });
        assert_eq!(calls, 2, "a cached day sends no request, even offline");
        assert_eq!(again_offline, BriefOpen::Card(card("back online")));
    }

    /// The `key: value` lines inside `"  <section>:"` — a component's or a
    /// token scale's own block — bounded by the section's indentation.
    fn design_block<'a>(design: &'a str, section: &str) -> Vec<&'a str> {
        let mut out = Vec::new();
        let mut base: Option<usize> = None;
        for line in design.lines() {
            let trimmed = line.trim_start();
            if trimmed.is_empty() {
                continue;
            }
            let indent = line.len() - trimmed.len();
            match base {
                None => {
                    if trimmed == format!("{section}:") {
                        base = Some(indent);
                    }
                }
                Some(base) => {
                    if indent <= base {
                        break;
                    }
                    out.push(trimmed);
                }
            }
        }
        out
    }

    /// `key`'s value inside a block, with the quotes DESIGN.md wraps a token in.
    fn block_value<'a>(block: &[&'a str], key: &str) -> Option<&'a str> {
        block.iter().find_map(|line| {
            line.strip_prefix(&format!("{key}:"))
                .map(|value| value.split('#').next().unwrap_or("").trim().trim_matches('"'))
        })
    }

    /// A `Npx` token as its number, so a design value can be compared to the
    /// number the shell and the UI set.
    fn px(value: &str) -> f64 {
        value
            .trim_matches(|c: char| !c.is_ascii_digit() && c != '.')
            .parse()
            .unwrap_or_else(|e| panic!("not a pixel value: {value:?} ({e})"))
    }

    #[test]
    fn tray_item_and_window_match_the_design() {
        // R6 is a claim about the design, so the test reads DESIGN.md instead
        // of restating it: a token or an ordering that moves in the document
        // has to move in the card too.
        let docs = format!("{}/../../docs", env!("CARGO_MANIFEST_DIR"));
        let design = std::fs::read_to_string(format!("{docs}/DESIGN.md")).expect("DESIGN.md");

        // The tray: the brief is the menu's first line, above the panel's.
        let head = crate::tray::menu_head();
        assert_eq!(head[0], (BRIEF_ITEM_ID, TRAY_ITEM));
        assert_eq!(head[1], ("show_panel", "Show Result Panel"));
        assert_ne!(BRIEF_ITEM_ID, "show_panel", "its own door, not the panel's");
        let tray = design_block(&design, "tray-menu");
        let first_item = tray
            .iter()
            .find(|line| line.starts_with("- "))
            .expect("the tray-menu component lists its items");
        assert!(
            first_item.contains("daily brief"),
            "the brief is the menu's first line: {first_item}"
        );
        assert!(
            first_item.contains("opens brief card"),
            "the first line opens the card: {first_item}"
        );

        // The z-order (`DESIGN.md:410`): ptt-pill < daily-brief < panel, and
        // the shell's levels say the same thing.
        let hierarchy = design
            .lines()
            .find(|line| line.contains("Floating-surface hierarchy"))
            .expect("DESIGN.md:410's hierarchy");
        let order = hierarchy
            .rsplit("**")
            .next()
            .expect("the hierarchy list")
            .trim()
            .trim_end_matches('.')
            .split('<')
            .map(str::trim)
            .collect::<Vec<_>>();
        let at = |name: &str| {
            order
                .iter()
                .position(|entry| *entry == name)
                .unwrap_or_else(|| panic!("{name} missing from {order:?}"))
        };
        assert!(at("ptt-pill") < at("daily-brief"));
        assert!(at("daily-brief") < at("panel"));
        assert!(at("panel") < at("capture-overlay"));
        assert!(
            crate::panel::window_level(BRIEF_WINDOW.label)
                < crate::panel::window_level(crate::panel::PANEL_LABEL),
            "the card cannot be painted over the panel it arrived beside"
        );
        assert!(
            crate::panel::window_level(BRIEF_WINDOW.label) > 0,
            "above ordinary windows, as a floating surface"
        );

        // The surface (`DESIGN.md:248-255`): the component's own radius token,
        // which the UI draws from the same step of the scale.
        let component = design_block(&design, "daily-brief");
        let rounded = block_value(&component, "rounded").expect("the card's rounded token");
        assert_eq!(rounded, "{rounded.xl}", "the component names its step");
        let scale = design_block(&design, "rounded");
        let radius = px(block_value(&scale, "xl").expect("rounded.xl"));
        assert_eq!(radius, 18.0);

        let ui = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../ui/src/components/brief/DailyBrief.tsx"
        ))
        .expect("the card's view");
        assert!(
            ui.contains("rounded-xl"),
            "the view draws the designed radius: {radius}"
        );
        let tailwind = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../ui/tailwind.config.ts"
        ))
        .expect("the UI's token scale");
        assert!(
            tailwind.contains(&format!("xl: \"{radius}px\"")),
            "the UI's xl step is the design's xl step"
        );
        assert!(
            component
                .iter()
                .any(|line| line.starts_with("shadow:") && line.contains("e3")),
            "the card carries the panel's elevation"
        );

        // The size: the panel's width (`{spacing.panel-w}`), tall enough for
        // the greeting, the line and three highlights.
        let spacing = design_block(&design, "spacing");
        assert_eq!(
            BRIEF_WINDOW.width,
            px(block_value(&spacing, "panel-w").expect("spacing.panel-w"))
        );
        assert!(BRIEF_WINDOW.height >= 180.0 && BRIEF_WINDOW.height <= 320.0);

        // The window itself: one label, the card's view, never the keyboard.
        assert_eq!(BRIEF_WINDOW.label, BRIEF_LABEL);
        assert_eq!(BRIEF_WINDOW.url, BRIEF_VIEW);
        assert!(BRIEF_WINDOW.url.contains("view=brief"));
        assert!(BRIEF_WINDOW.always_on_top);
        assert!(BRIEF_WINDOW.joins_fullscreen_spaces);
        assert!(!BRIEF_WINDOW.takes_focus, "the card never takes the keyboard");
    }
}
