---
feature: find-a-capture-by-its-text
branch: feat/find-a-capture-by-its-text
base: stage
rfc: docs/rfc/RFC-0021-capture-text-search.md
surface: ui
visual: true
order: 235
depends: []
---

# Find a capture by its text

- **Owner:** Maxxoto
- **Status:** Proposed — awaiting review
- **Refs:** `shell/src-tauri/src/capture_store.rs:173-179` (`TimelineFilter` has no text
  field) · `:450-473` (`timeline` filters only day/app/scope) · `:1061-1088` (captures
  schema is metadata only) · `:286-372` (`insert` writes image, sidecar and row with no
  text) · `:898-922` (index migration) · `shell/src-tauri/src/timeline.rs:30-39`
  (`TimelineQuery`) · `shell/ui/src/components/timeline/TimelineView.tsx:300-316`
  (client-side metadata filter over loaded rows) · `:479` (filter placeholder) ·
  RFC-0003 §3 (v0 excludes OCR) · RFC-0021

## 1. Problem

The timeline knows what app and window a capture came from, but not what words were on the
screen. Nothing in the shell or UI recognizes text today:

```
$ grep -rniE 'ocr|VNRecognizeText|VNImageRequestHandler' shell/src-tauri/src shell/ui/src | wc -l
       0
$ grep -n "Vision\|VNRecognize" shell/src-tauri/Cargo.lock | wc -l
       0
```

The store holds metadata only — no text column exists:

```
$ sed -n '1061,1069p' shell/src-tauri/src/capture_store.rs
CREATE TABLE IF NOT EXISTS captures (
    capture_id TEXT PRIMARY KEY,
    ts INTEGER NOT NULL,
    day TEXT NOT NULL,
    scope TEXT NOT NULL,
    display_id TEXT NOT NULL,
    app TEXT,
    window_title TEXT,
    path TEXT NOT NULL,
```

And the timeline search compares only metadata, in the browser, over the rows it already
loaded:

```
$ sed -n '300,316p' shell/ui/src/components/timeline/TimelineView.tsx
  const trimmed = query.trim().toLowerCase();
  const filtered = useMemo(() => {
    if (!trimmed) return rows;
    return rows.filter((row) => {
      const haystack = [
        row.capture_id,
        row.app ?? "",
        row.window_title ?? "",
        row.scope,
        localDayKey(row.ts_ms),
        formatDayLabel(row.ts_ms),
      ]
        .join(" ")
        .toLowerCase();
      return haystack.includes(trimmed);
    });
  }, [rows, trimmed]);
```

The placeholder promises only metadata too: `Filter by app, window, capture id, or day…`
(`TimelineView.tsx:479`). A person who remembers the error string or the invoice number
from a screenshot — but not the day, app or window title — gets "Nothing matches that
filter." even though the image is on disk; a capture outside the newest loaded page cannot
be found by any query at all.

Cost: the capture the person already took cannot be retrieved by the thing they remember
about it, so they have to scroll by day or retake/re-copy the screen.

## 2. Solution

Extract on-device text from each new capture with the macOS Vision framework and store it
with the capture's sidecar and SQLite row, then teach the timeline query to match a `text`
filter across all captures and all their stored text. The timeline search box asks the
shell for matches across the whole store (not just the loaded page), and a text-only match
shows a short snippet of the recognized screen text on the card. Existing captures get a
one-time background backfill, and every delete path removes the text with the capture.
Nothing leaves this Mac and no new dependency is added (RFC-0021).

| Rejected | Reason |
| --- | --- |
| Filter OCR text in the browser over the loaded rows | The newest 1000 rows are not the store; a capture older than the page still cannot be found, and sending every capture's text to the webview bloats the timeline payload |
| Cloud OCR or a remote vision model | Screen text is the most sensitive content the app holds; RFC-0009 requires local-only storage and extraction |
| Add a language/OCR toggle to Settings | The system framework detects languages on-device; a toggle adds a control to maintain without a real decision behind it |
| Answer questions over capture text with an LLM | Finding a capture by a remembered word is the gap; semantic answers over the store are a separate product surface |
| Only index new captures and leave old ones metadata-only | A user with an existing store would still be unable to search the screenshots they already took |
| Store text only in SQLite and not the sidecar | The index is rebuildable from sidecars; a rebuild would silently drop all recognized text |

## Northstar

- **Metric:** Count of the feature's five shipped guarantees that hold: on-device extraction
  saves screen text with a capture and survives extraction failure, a `text` timeline query
  matches metadata and extracted text across the whole store with filters and paging,
  migration/rebuild/backfill/delete keep the text index in step, the timeline search box
  queries the shell and shows the matching screen-text snippet, and the committed visual
  proof shows the matched timeline
- **Command:** `bash scripts/northstar/find-a-capture-by-its-text.sh` → one number on stdout, exit 0 only when the count equals the target
- **Target:** 5
- **Last measured:** 5 — 2026-12-31

## 3. Requirements

- [x] R1 — When a capture is saved through a live capture path (hotkey, tray item, region
  commit or unboxed ask), the shell shall run macOS Vision text recognition on the frame
  and store the trimmed recognized lines with the capture's sidecar and index row; when
  recognition returns empty or fails, the capture shall still be saved with no text and the
  save shall not fail.
  - Serves: the words on the captured screen are discarded, so searching them is impossible.
  - Gate: `cd shell/src-tauri && cargo test --lib capture_text::tests::extracts_text_and_saves_capture_even_when_extraction_fails` → `1 passed`
  · evidence: docs/evidence/2026-12-24/find-a-capture-by-its-text/R1.md
- [x] R2 — When `timeline_list` or `timeline.query` receives a `text` filter, the store
  shall return captures newest-first whose metadata (`capture_id`, `app`, `window_title`)
  or extracted screen text contains that value as a case-insensitive substring, AND it
  with the existing `day`/`app`/`scope` filters, apply `limit`/`offset` to the full
  matching sequence across the whole store, and keep queries without `text` unchanged.
  - Serves: the filter box only matches the metadata of the newest loaded page.
  - Gate: `cd shell/src-tauri && cargo test --lib capture_store::tests::text_query_searches_whole_store_with_filters_and_paging` → `1 passed`
  · evidence: docs/evidence/2026-12-24/find-a-capture-by-its-text/R2.md
- [x] R3 — When an existing store is opened or rebuilt, the shell shall add the text column
  without losing rows, preserve stored text through `rebuild_index`, backfill missing text
  once in the background without resurrecting a deleted capture, and every delete path
  (single capture, local day, all, trim) shall remove that capture's text so a deleted
  capture never appears in a text search.
  - Serves: existing screenshots stay invisible and deleted screen text would remain searchable.
  - Gate: `cd shell/src-tauri && cargo test --lib capture_store::tests::migration_backfill_rebuild_and_delete_keep_text_in_step` → `1 passed`
  · evidence: docs/evidence/2026-12-24/find-a-capture-by-its-text/R3.md
- [x] R4 — When the person types in the timeline search box, the window shall request
  `text` matches from the shell across the whole store (keeping the current paging and
  ignoring responses from an older query), restore the unfiltered newest-first timeline
  when cleared, and display a short excerpt of the captured screen text on a card whose
  match came from that text.
  - Serves: a remembered word must find a capture outside the loaded page and show why it matched.
  - Gate: `pnpm --dir shell/ui exec playwright test tests/timeline-text-search.spec.ts --grep "searches the whole store and explains a screen text match"` → `1 passed`
  · evidence: docs/evidence/2026-12-24/find-a-capture-by-its-text/R4.md
- [x] R5 — The PRD shall show the shipping timeline with a search query matching a capture
  by its screen text, with the match excerpt visible, in the dawn and night themes.
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-24/find-a-capture-by-its-text/ui-capture-text.png` → exit 0
  · evidence: docs/evidence/2026-12-24/find-a-capture-by-its-text/R5.md

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. R1–R3 are Rust and
name their own `cargo test --lib` gates; R4–R5 touch the timeline UI and name their
Playwright and image gates above.

## 4. Visual

![Timeline search matching a capture by its screen text, with the excerpt shown on the card](docs/evidence/2026-12-24/find-a-capture-by-its-text/ui-capture-text.png)

The target image shows the shipping timeline window with `verification` typed into the
search box: one card matched by metadata and one card matched only by its recognized screen
text, with the excerpt under the title, in the dawn and night themes. An implementing run
captures it with
`node shell/ui/scripts/capture-design-screens.mjs --only capture-text --out docs/evidence/2026-12-24/find-a-capture-by-its-text`
from the shipping components.

## 5. Out of scope

- Semantic/embedding search, summarization or LLM answers over capture text.
- Cloud OCR, remote extraction or syncing recognized text anywhere off this Mac.
- A Settings toggle or OCR language picker.
- Editing, redacting or translating recognized text.
- Indexing the macOS accessibility tree separately from the captured pixels.
- Changing the local-context MCP `search_captures` contract (RFC-0020).
- Synchronous re-OCR of the whole existing store during app launch.

## 6. History

- 2026-12-24 — PRD written.
- 2026-12-24 — R1 implemented: macOS Vision extraction in `capture_text.rs` and
  `capture::store_captured` used by all three live save seams; text stored in sidecar and
  index; extraction failure still saves the capture.
- 2026-12-24 — R2 implemented: `text` on `TimelineFilter`/`TimelineQuery` searches
  metadata and recognized screen text across the whole store case-insensitively, ANDs
  with day/app/scope and pages the full matching sequence; `TimelineRow.text_match`
  carries the bounded excerpt for OCR matches.
- 2026-12-24 — R3 implemented: `CaptureStore::backfill_ocr_text` and
  `capture_text::backfill_missing` scan rows missing text without holding the index lock
  and never resurrect a capture deleted mid-extraction; startup spawns the background
  backfill; migration, rebuild and every delete path keep the text index in step.
- 2026-12-24 — R4 implemented: the timeline search box debounces a whole-store
  `timeline_list` request carrying `text`, guards stale responses with a request token,
  keeps `text` on older pages, reloads the unfiltered first page when cleared, and renders
  `text_match` under a card matched by screen text; placeholder and help copy name screen
  text.
- 2026-12-24 — R5 implemented: `capture-text` group added to `capture-design-screens.mjs`
  and the both-theme timeline search image captured to
  `docs/evidence/2026-12-24/find-a-capture-by-its-text/ui-capture-text.png`.
- 2026-12-24 — northstar measured at 5/5: added the missing northstar command
  (`scripts/northstar/find-a-capture-by-its-text.sh`) that runs the three Rust
  guarantees, the Playwright whole-store search test and checks the committed
  both-theme visual proof; recorded the result and audited the timeline search
  path (search box wired to whole-store `timeline_list`, clear control, snippet
  rendering, no dead controls).
- 2026-12-24 — northstar command hardened after review: the image leg reads the
  PRD's own markdown link and checks that file, pnpm retries with the registry
  when the offline store is cold, and early failures diagnose on stderr.
- 2026-12-31 — northstar measured at 5/5 again; the user-visible search audit found
  the search box still promised day filtering after the whole-store query replaced
  the browser filter, so `text` now also matches the capture's local day key and
  displayed day label, covered by the R2 test and a day-label unit test.
