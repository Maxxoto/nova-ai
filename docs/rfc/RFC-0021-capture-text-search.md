# RFC-0021 — Extract on-device screen text and search the capture timeline by it

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-0001](RFC-0001-desktop-companion.md) (Ruoxi desktop companion)
- **Relates to:** [RFC-0003](RFC-0003-screen-capture.md) (amends §3 Non-Goals OCR and §4.4 searchable timeline) · [RFC-0009](RFC-0009-privacy-offline.md) (local-first privacy) · [RFC-0020](RFC-0020-local-context-mcp.md) (read-only MCP search stays metadata-only in this RFC)
- **Covers (PRD):** [`docs/prd/find-a-capture-by-its-text.md`](../prd/find-a-capture-by-its-text.md)
- **Measured on:** macOS 26.0.1, Apple M4, debug shell build from `origin/stage` `55278ec2`
- **Milestone:** post-M3 — a usability improvement to the shipped capture timeline

---

## 1. Summary

The timeline can only search metadata that the capture already carries — app, window title,
capture id and day. The words that were on screen are not stored anywhere: `grep -rniE
'ocr|VNRecognizeText|VNImageRequestHandler' shell/src-tauri/src shell/ui/src | wc -l`
prints `0`, the capture schema has no text column (`shell/src-tauri/src/capture_store.rs:1061-1088`),
and the timeline filter compares only the loaded rows' metadata in the browser
(`shell/ui/src/components/timeline/TimelineView.tsx:300-316`).

**The decision:** extract recognized text from every new capture on this Mac with the
system Vision framework (`VNRecognizeTextRequest`, no new crate and no network), store the
trimmed lines with the capture and its SQLite row, accept a `text` filter in `timeline_list`
and `timeline.query`, and let the timeline search box query the whole store and show a
short snippet of the matching screen text. Existing captures without text get one
background, idempotent backfill; deleting a capture deletes its text with it.

## 2. Motivation

- A person who remembers *what the screen said* ("verification", "Invoice 4482", the error
  string) cannot find the screenshot in the timeline. The filter box only matches app,
  window, capture id and day, and only over the newest page of up to 1000 rows held in the
  webview (`TimelineView.tsx:20`, `:300-316`).
- RFC-0003 §3 deliberately deferred OCR to later ("the LLM reads pixels"). Since then the
  timeline grew paging and pinning, while the 2026-12-23 productivity research note ranked
  searchable capture text as the second highest-value gap after the MCP bridge.
- The capture is already on disk and already indexed; the text the user needs to search is
  printed on the very pixels the store already holds. Re-capturing or copy-pasting the
  screen into another app is the step this feature removes.
- The data is private screen content. Extraction on-device with macOS Vision keeps the same
  local-first boundary as the capture store (RFC-0009): no upload, no cloud OCR, and text
  disappears with the capture's sidecar and row.

## 3. Scope

### In

1. A `capture_text` module that extracts recognized lines from a capture image on macOS
   with the system Vision framework and returns trimmed text, or `None` on failure/empty.
2. A single save helper used by the live capture seams (`capture_gate`, `overlay`, `ask`)
   that extracts text and stores it with the capture sidecar and index; extraction failure
   never fails or delays the capture save beyond the extraction attempt.
3. A `captures.ocr_text` column, migration of existing indexes, reconstruction from
   sidecars in `rebuild_index`, and a one-time background backfill for existing captures
   that lack text.
4. A `text` filter on `TimelineFilter`, `TimelineQuery`, `timeline_list` and
   `timeline.query`: case-insensitive substring match over metadata and extracted text,
   ANDed with the existing `day`/`app`/`scope` filters, ordered newest first with
   `limit`/`offset` applied to the matching sequence across the whole store.
5. A per-row `text_match` snippet computed by the shell for text matches, rendered on the
   timeline card; the timeline search box queries the shell instead of filtering only the
   loaded page, ignores stale responses, and restores the timeline when cleared.
6. Removal of text with every delete path (single, local day, all, trim) and a northstar
   script counting the five shipped guarantees.

### Out

- **Semantic/embedding search or LLM answers over capture text:** this feature finds a
  capture by words the user remembers; answering questions over the store is a separate
  product surface with its own cost and grounding model.
- **Cloud OCR or any remote extraction service:** violates RFC-0009's local-only promise
  for screen content; Vision runs on this Mac.
- **A Settings knob or language picker:** the switch would add a control to maintain for
  every capture; Vision's automatic language detection covers the shipped macOS languages
  and no UI control is added.
- **Redaction, editing or translating recognized text:** the text is a search index over
  the capture, not a new document to edit; redaction is a separate privacy feature.
- **Indexing the macOS accessibility tree or app UI state separately:** Vision reads the
  saved pixels, which is the artifact the store already owns and the user already chose to
  keep.
- **Changing the local-context MCP server:** RFC-0020 is its own decision and its
  `search_captures` stays metadata-only there; a later PRD may expose this column without
  changing the capture pipeline.
- **Re-running OCR on every existing capture synchronously at launch:** startup must not
  block on the store; backfill runs once in the background and tolerates a deleted or
  missing image.

## 4. Detailed Design

### 4.1 What the system does today

- Captures are rows in SQLite (`shell/src-tauri/src/capture_store.rs:1061-1088`) whose
  columns are metadata only (`capture_id`, `ts`, `day`, `scope`, `display_id`, `app`,
  `window_title`, `path`, dimensions, scale, hash, retention, auto, selection, target pid,
  insertion). No text is extracted or stored.
- `CaptureStore::timeline` (`capture_store.rs:450-473`) filters only `day`, `app` and
  `scope` and returns `LIMIT ?4 OFFSET ?5`. `TimelineFilter` (`capture_store.rs:173-179`)
  and `TimelineQuery` (`shell/src-tauri/src/timeline.rs:30-39`) have no `text` field, and
  `to_filter` (`timeline.rs:77-89`) copies only the existing fields.
- The timeline window loads one page of up to 1000 rows
  (`TimelineView.tsx:20`, `:272`) and its search box filters that array in the browser by
  `capture_id`, `app`, `window_title`, `scope` and day (`TimelineView.tsx:300-316`), with
  the placeholder "Filter by app, window, capture id, or day…" (`TimelineView.tsx:479`).
  A match outside the loaded page is never requested.
- Every live save path calls `store.insert(&capture::to_new_capture(...))`:
  `capture_gate.rs:125` (hotkeys and tray capture items), `overlay.rs:460` (region
  commit), `ask.rs:261` (unboxed ask capture). `CaptureStore::insert`
  (`capture_store.rs:286-372`) writes the image, the JSON sidecar, and the row; the sidecar
  is the source of truth `rebuild_index` (`capture_store.rs:241-283`) replays. Delete paths
  are `delete_one` (`:509`), `delete_local_day` (`:539`), `delete_where` (`:609-610`) and
  `trim_locked` (`:709`).
- The shell already links Apple frameworks and speaks Objective-C through `objc2` and
  `objc2-foundation` (`shell/src-tauri/Cargo.toml:45-53`); no Vision binding or extraction
  code exists in the crate (`Vision`/`VNRecognize` occurrences in `Cargo.lock`: `0`).

### 4.2 The decision

Add `shell/src-tauri/src/capture_text.rs`. On macOS it calls the system Vision framework
through the existing `objc2` runtime message sends and `#[link(name = "Vision", kind =
"framework")]`, creating a `VNImageRequestHandler` from the capture image's `NSData` and
running one accurate `VNRecognizeTextRequest` with language correction on; it joins the
trimmed top candidates' strings in reading order and returns `None` for an empty result or
any error. On non-macOS it returns `None` (the shell ships macOS only, RFC-0002 §4.1).

Add one helper `capture::store_captured(store, captured)` that extracts text from the PNG
bytes, then calls `CaptureStore::insert_with_text(new, text.as_deref())`. The three live
seams (`capture_gate.rs`, `overlay.rs`, `ask.rs`) call that helper instead of calling
`store.insert` directly; `CaptureStore::insert` stays as a wrapper around
`insert_with_text(new, None)` so existing store tests and fixtures keep their fast,
deterministic path. `CaptureRecord` gains
`#[serde(default, skip_serializing_if = "Option::is_none")] pub ocr_text: Option<String>`
so the sidecar carries it and older sidecars without it still deserialize;
`rebuild_index` copies it back, and `delete_*` removes it with the row and sidecar.

The store opens with a migration adding `ocr_text TEXT` when missing (`migrate_index`,
`capture_store.rs:898-922`) and spawns one background backfill from `lib.rs` startup
(`CaptureStore::backfill_ocr_text`) that scans rows where `ocr_text IS NULL` and the image
file still exists, calls an injectable extractor, and writes the sidecar + column only if
the row still exists (so a deletion during backfill is never resurrected).

`TimelineFilter` and `TimelineQuery` gain `text: Option<String>`; `to_filter` trims and
drops blank strings. `CaptureStore::timeline` applies `day`/`app`/`scope` in SQL, then
filters the ordered records in Rust with Unicode lowercase substring matching over
`capture_id`, `app`, `window_title` and `ocr_text`, and applies `offset`/`limit` to the
matching sequence so paging walks all matches in the whole store. `TimelineRow` gains
`text_match: Option<String>`: when a `text` filter matched the OCR text, the shell returns
a ≤120-character excerpt around the first match (ellipses when truncated), computed by a
pure `match_snippet` helper; metadata-only matches return `None`.

The timeline window keeps the existing no-query first page, but when the trimmed query is
non-empty it debounces ~150 ms and calls `timeline_list` with `{limit, offset, text}`
instead of filtering the loaded array. Responses are guarded by a monotonic request token so
a slower earlier query cannot overwrite a newer one; clearing the box reloads the first
unfiltered page; "Load older" includes the active `text` filter. `CaptureCard` renders
`row.text_match` when present under the title, and the placeholder/help copy names screen
text.

| Option | Cost | Why rejected |
| --- | --- | --- |
| Do OCR in the Python brain or a new Swift helper process | Sidecar runs only while the shell supervises it; spawning Swift per capture adds a process and flattens store paths | The shell already owns capture bytes, sidecars and the SQLite schema; Vision is callable in-process from the existing `objc2` dependencies |
| Add a new OCR crate (`objc2-vision` or an OCR engine) | Network fetch, new audit surface, possible model download | The system framework already ships with macOS; the existing `objc2`/`objc2-foundation` crates can message it directly without a new dependency |
| Match only in the browser over the loaded rows (extend `haystack` with OCR text) | Zero backend change, but only searches the newest 1000 rows and sends every capture's OCR text in the page payload | The user must find a capture outside the loaded page; whole-store query belongs in SQLite and returns only matching rows |
| FTS5 virtual table over `ocr_text` | Fast token matching, but FTS5 tokenizes words and does not match arbitrary substrings without a trigram tokenizer, plus extra triggers/rebuild state | The store is local and bounded by the 5 GiB cap; a Unicode substring pass over metadata-filtered rows is simpler and matches exactly what the user typed; §4.3 measures it on 5 000 rows before shipping |
| Run Vision synchronously for all existing captures on first open | Simple, no empty state for old captures | A large store would stall launch/backfill on hundreds of multi-megapixel frames; background backfill keeps the window usable and is idempotent |
| Store OCR text only in SQLite, not in the sidecar | Smaller sidecars | The sidecar is the source of truth `rebuild_index` replays; text only in SQLite disappears on a rebuild or loses a deleted capture's text cleanup |

### 4.3 Measurement protocol

The northstar command `bash scripts/northstar/find-a-capture-by-its-text.sh` runs the five
named legs (one Rust extraction/save leg, one Rust store query leg, one Rust
migration/backfill/rebuild/delete leg, one Playwright timeline search-and-snippet leg, and
the committed evidence image leg), counts the passing legs and prints that number; exit 0
only when the count is 5. The baseline is 0 of 5 because `capture_text.rs` and the `text`
filter do not exist yet. Measurements run on the development Mac above with `cargo test
--lib` and the Playwright harness against `shell/ui`.

Before the slice ships, a local check on that Mac also measures the store query on a store
seeded with 5 000 captures (each with a ~1 KB `ocr_text`) and requires a 1-character
substring search to return within 100 ms; if it misses, the RFC is amended with an FTS5
trigram index before shipping. This is a design check recorded in the evidence, not a
lowered gate.

### 4.4 Packaging

No crate feature, vendored library or new dependency: the module links the system `Vision`
framework already present on macOS and uses the existing `objc2`, `objc2-foundation` and
`rusqlite` entries in `shell/src-tauri/Cargo.toml`. No resource ships in
`tauri.conf.json` and the `nova-shell` binary keeps its existing bundle and signing. The
extracted text lives in the existing capture sidecar JSON and the existing
`capture_index.sqlite`, bounded by the store's retention policy.

### 4.5 Rollback

Remove the `capture_text` module declaration, revert the three seam calls from
`capture::store_captured` back to `store.insert(&capture::to_new_capture(...))`, remove the
`ocr_text` field from `CaptureRecord` and the `text` filter from the timeline/store, and
stop spawning the backfill in `lib.rs`. Because `CaptureRecord` uses `#[serde(default)]`,
an older binary reads sidecars written with `ocr_text` and ignores the unknown field; the
extra `ocr_text` column is harmless to the older `SELECT` and `INSERT` statements. Existing
captures keep their images and metadata; text already written stays inert in the sidecars
until its capture is deleted, or can be cleared by deleting the field in a later cleanup.
No migration drops data and no capture is lost on rollback.

## 5. Interfaces and data structures

- `capture_text::extract_text(image_bytes: &[u8]) -> Option<String>` — macOS Vision
  recognition over PNG/JPEG bytes; trimmed lines joined by `\n`, `None` on error/empty.
- `capture_text::backfill_missing(store: &CaptureStore, extract: &dyn Fn(&[u8]) -> Option<String>) -> Result<usize>`
  — idempotent scan of rows with `ocr_text IS NULL` and an existing image; updates sidecar
  and row under the store lock, skipping deleted/missing captures; returns how many rows
  gained text.
- `capture::store_captured(store: &CaptureStore, captured: Captured) -> Result<InsertOutcome>`
  — extracts text from `captured.png`, then inserts with text.
- `CaptureRecord.ocr_text: Option<String>` — optional serde field in the sidecar JSON and
  the `captures.ocr_text` SQLite column (nullable `TEXT`).
- `CaptureStore::insert_with_text(&self, new: &NewCapture, ocr_text: Option<&str>) -> Result<InsertOutcome>`
  — the one insert path writing the text column; `insert` calls it with `None`.
- `CaptureStore::backfill_ocr_text(&self, extract: &dyn Fn(&[u8]) -> Option<String>) -> Result<usize>`
  — testable implementation behind the startup background thread.
- `TimelineFilter.text: Option<String>` and `TimelineQuery.text: Option<String>` — trimmed
  by `to_filter`, absent/blank means no text filter; propagated through `timeline_list`
  and `CaptureRouter`'s `timeline.query` params.
- `TimelineRow.text_match: Option<String>` — ≤120-character excerpt around the first OCR
  match (with `…` where truncated), present only when the `text` filter matched `ocr_text`.
- `timeline::match_snippet(text: &str, needle: &str) -> Option<String>` — pure helper used
  by the row mapper and unit tests.
- Timeline UI search request: `invokeTauriAsync("timeline_list", { filter: { limit, offset,
  text } })` when the query is non-empty; `row.text_match` renders in `CaptureCard` as the
  screen-text match line.

## 6. Risks and failure modes

| Risk | How it shows up | Mitigation |
| --- | --- | --- |
| Vision recognition is slow or unavailable on a frame | Capture save waits or throws, losing the capture | Extraction returns `Option`; failure/empty stores `None` and the capture still saves; §4.3 records extraction time and query time on the dev Mac |
| OCR misreads or returns no text | A remembered word finds nothing or the snippet shows the wrong word | Search matches stored text truthfully and shows the snippet from the capture; metadata filters still work; no invented text or LLM rewrite |
| Extracted screen text outlives a delete | A deleted capture's words still match a search | Every delete path removes the sidecar/row text with the capture and `backfill` guards row existence before writing; R3 tests single/day/all/trim deletion |
| Index migration breaks an existing store or rebuild drops text | Old captures vanish or lose searchability | `migrate_index` only adds a nullable column, `rebuild_index` copies `ocr_text` from sidecars, R3 tests migrating an old schema and rebuilding |
| Backfill races a delete or trim | Deleted capture text reappears or a sidecar is rewritten | Lock the store, re-check row existence and update only matching rows; never recreate a missing image/sidecar |
| A stale UI search response overwrites a newer query | Results jump to an old query | Monotonic request token per query; ignore responses whose token is no longer current; R4 Playwright test resolves an older request after a newer one |
| Large OCR text bloats a sidecar or result payload | Slow page reads or large IPC | Store trimmed lines only; `TimelineRow` sends only a ≤120-character `text_match`, never the whole `ocr_text` |
| Sensitive text is now stored in plaintext | Privacy surprise | Same local store and sidecar as the image, deleted together, never sent over the network; RFC-0009 boundary unchanged and no cloud path exists |

## 7. Open questions

1. Should a later PRD expose this stored text through the local-context MCP
   `search_captures` tool? Not blocking: that server is read-only and its contract
   (RFC-0020) explicitly excludes OCR until its own PRD updates it.

## 8. Dependencies

| Dependency | Kind | Version or pin | Why |
| --- | --- | --- | --- |
| Vision framework (`VNRecognizeTextRequest`, `VNImageRequestHandler`) | system framework | macOS 10.15+ (measured on macOS 26.0.1) | On-device text recognition, linked with `#[link(name = "Vision", kind = "framework")]` |
| `objc2` / `objc2-foundation` | crate | already in `shell/src-tauri/Cargo.toml` (`0.6` / `0.3`) | Objective-C message sends and `NSData`/`NSString`/`NSArray` glue; no new crate |
| `rusqlite` | crate | already in `shell/src-tauri/Cargo.toml` (`0.40.2`) | `ocr_text` column, migration and filtered query |
| [RFC-0003](RFC-0003-screen-capture.md) | RFC | implemented (this RFC amends its v0 OCR exclusion) | Capture store, sidecar and timeline contract |
| [RFC-0009](RFC-0009-privacy-offline.md) | RFC | implemented | Local-only storage and deletion boundary |

## 9. Acceptance mapping

| RFC section | Decision | PRD requirement | Gate |
| --- | --- | --- | --- |
| §4.2, §5 `extract_text` / `store_captured` | On-device Vision extraction saved with every live capture, failure keeps the capture | `R1` | `cd shell/src-tauri && cargo test --lib capture_text::tests::extracts_text_and_saves_capture_even_when_extraction_fails` → `1 passed` |
| §4.2, §5 `TimelineFilter.text` / `timeline` | Whole-store case-insensitive substring over metadata and OCR text, ANDed with filters, paged | `R2` | `cd shell/src-tauri && cargo test --lib capture_store::tests::text_query_searches_whole_store_with_filters_and_paging` → `1 passed` |
| §4.2, §5 migration / backfill / delete | Old index migrates, rebuild keeps text, background backfill is idempotent, all delete paths clear text | `R3` | `cd shell/src-tauri && cargo test --lib capture_store::tests::migration_backfill_rebuild_and_delete_keep_text_in_step` → `1 passed` |
| §4.2, §5 timeline UI | Search box queries the shell for `text`, guards stale responses, restores unfiltered timeline, shows `text_match` snippet | `R4` | `pnpm --dir shell/ui exec playwright test tests/timeline-text-search.spec.ts --grep "searches the whole store and explains a screen text match"` → `1 passed` |
| §4.2 visual proof | Timeline shows a query matching a capture by its screen text with the snippet in both themes | `R5` | `test -s docs/evidence/2026-12-24/find-a-capture-by-its-text/ui-capture-text.png` → exit 0 |

## 10. Milestone alignment

Post-M3 usability improvement over the shipped capture timeline (`order: 235`), after the
local-context MCP proposal (`order: 230`) and independent of it. It unblocks the later step
of letting external agents search capture text by making the text exist locally first; no
existing feature depends on it today.

## 11. Changelog

- 2026-12-24 — RFC written for the `find-a-capture-by-its-text` proposal.
