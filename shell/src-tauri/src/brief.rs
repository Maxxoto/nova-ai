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

use serde::{Deserialize, Serialize};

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
const TRAY_ITEM: &str = "Daily brief";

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
}
