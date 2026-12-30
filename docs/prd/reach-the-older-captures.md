---
feature: reach-the-older-captures
branch: feat/reach-the-older-captures
base: stage
rfc: docs/rfc/RFC-0003-screen-capture.md
surface: shell
visual: true
order: 95
depends: []
---

# Reach the captures older than the newest page

- **Owner:** Maxxoto
- **Status:** Implemented (2026-12-10) — 4/4 requirements ticked, merged in [#77](https://github.com/Maxxoto/nova-ai/pull/77); evidence in [`docs/evidence/2026-12-10/reach-the-older-captures/`](../evidence/2026-12-10/reach-the-older-captures/)
- **Refs:** `shell/ui/src/components/timeline/TimelineView.tsx:20` (`LOAD_LIMIT = 1000`) ·
  `:264` (the only `timeline_list` call, with no offset) · `:290-310` (the filter runs over
  the loaded rows) · `:76-77` and `:466-472` (the window counts what it left out and offers
  more of what it has) · `shell/src-tauri/src/timeline.rs:27-34` (`TimelineQuery`) ·
  `timeline.rs:73-84` (`to_filter` hard-codes `offset: 0`) ·
  `shell/src-tauri/src/capture_store.rs:172-179` (`TimelineFilter.offset`) ·
  `capture_store.rs:446-463` (`LIMIT ?4 OFFSET ?5`) ·
  `shell/src-tauri/src/settings.rs:113-118` (the 5 GiB byte cap) ·
  `capture_store.rs:1135-1150` (`capture_store_stats` reads every row)

## 1. Problem

The timeline window reads one page and never asks for a second. The page size is a constant,
`const LOAD_LIMIT = 1000;` at `shell/ui/src/components/timeline/TimelineView.tsx:20`, and it
is the only `timeline_list` call the view makes — `invokeTauriAsync("timeline_list", { filter:
{ limit: LOAD_LIMIT } })` at `:264`, with no `offset` and no follow-up request. Everything the
window offers afterwards is a slice of those rows: the filter box compares `rows` in the
browser (`:290-310`), the "Show more" button grows the render window inside the same array
(`:466-472`), and every day header comes from `groupByDay(visible)` over it.

The command cannot be asked for a second page either. `TimelineQuery` carries `day`, `app`,
`scope` and `limit` (`shell/src-tauri/src/timeline.rs:27-34`), and `to_filter` fills
`offset: 0` literally (`:83`). The store underneath already pages: `TimelineFilter.offset`
(`shell/src-tauri/src/capture_store.rs:172-179`) reaches the statement's `LIMIT ?4 OFFSET ?5`
(`:446-463`). The capability is there and no caller on the desktop path can use it.

Nothing shrinks the store to the window's cap. The trim policy is a byte budget — 5 GiB by
default (`shell/src-tauri/src/settings.rs:113-118`) — not a row count, so a thousand region
captures at a few hundred kilobytes each is a small fraction of the cap and a store can hold
many thousands of rows while the window shows the newest thousand. The window already knows
it is truncated: `StatsRow` computes `const truncated = stats !== null && stats.count >
loaded` (`TimelineView.tsx:76-77`) and prints "Counts cover the newest 1000 of 1432 captures."
— from a `capture_store_stats` that counted every row in the table
(`capture_store.rs:1135-1150`). It states the number it is hiding and offers nothing that
reaches one of them.

Cost: the capture is on disk, indexed, and searchable by nothing the window can reach. A
person who remembers screenshotting a contract three weeks ago types the app name into a box
whose placeholder says "Filter by app, window, capture id, or day…" (`TimelineView.tsx:418`)
and gets an empty result while the row sits in the store the whole time. The window says it
is hiding rows and then hides them for good.

## 2. Solution

Ask for the next page. `TimelineQuery` gains `offset`, `to_filter` passes it through unchanged
(absent means 0, so every current caller behaves exactly as it does today), and the timeline
window keeps the rows it has and asks for the next page when the person reaches the end of
them — appending, sorting and re-grouping in one place — stopping when a page comes back
shorter than it asked for, because that is the store saying there is nothing older. The count
line the window already computes becomes the thing that says how many are left.

Paging, deliberately, is not a bigger constant: the payload is rows SQLite has to read and the
window has to keep, so `limit: 100000` buys the same reach with a stall in front of it and no
way to stop halfway. Thumbnails stay what they are — the newest `THUMB_LIMIT` matching rows,
fetched one at a time — so a page costs one query, not one decode per row.

| Rejected | Reason |
| --- | --- |
| Raise `LOAD_LIMIT` to 10 000, or to a number "big enough" | The same silence at a different row: still one query, still one stall, still no way to ask for more, and the memory is paid by everyone on every open |
| One huge query, then slice it in the browser | The query would have to put every row in the webview before the window could cut it up; the reach is bought with an IPC payload and the first open pays for it |
| A day picker that queries `day = …` per click | The day is a filter, not the order: it cannot answer "keep going older", and it makes the person guess the day — the same problem one step later |
| A background loop that loads the store until it is exhausted | A 20 000-row store would make the window open slower than the app starts, for rows nobody asked to see |

## Northstar

- **Metric:** Count of the feature's seven reach guarantees that hold: the timeline query
  carries the offset it was asked for to the store, an absent offset still asks for the
  first page, the filter's offset reaches the store's paged statement, the window asks for
  the next page at the offset it already holds, a page shorter than it asked for ends the
  list on both the first and the older page, the count line names the rows still on disk and
  offers the control that loads them and says "every" once exhausted, and the shipped
  screenshot of the window past its first page is still in the repository
- **Command:** `n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; if out=$(cd shell/src-tauri && cargo test --lib --quiet timeline::tests::the_query_carries_the_offset_it_was_asked_for 2>&1) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'northstar leg failed: the query carries the offset it was asked for\n' >&2; fi; if out=$(cd shell/src-tauri && cargo test --lib --quiet capture_store::tests::paging_over_one_timestamp_is_stable_and_never_skips_a_row 2>&1) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'northstar leg failed: the filter offset pages the store without skipping\n' >&2; fi; ui=$(NO_COLOR=1 pnpm --dir shell/ui exec playwright test e2e/timeline.spec.ts 2>&1); ui_status=$?; if [ "$ui_status" -eq 0 ] && printf '%s\n' "$ui" | grep -q '✓.*loads the next page of captures older than the newest page'; then n=$((n+1)); else printf 'northstar leg failed: the window asks for the next page at the loaded offset\n' >&2; fi; if printf '%s\n' "$ui" | grep -q '✓.*does not offer a load control when one full page is the whole store' && printf '%s\n' "$ui" | grep -q '✓.*loads the next page of captures older than the newest page'; then n=$((n+1)); else printf 'northstar leg failed: a short page ends the list\n' >&2; fi; if printf '%s\n' "$ui" | grep -q '✓.*says how many are left and loads them without walking the list' && printf '%s\n' "$ui" | grep -q '✓.*ignores an older page that lands after the store was cleared'; then n=$((n+1)); else printf 'northstar leg failed: the count line names what is left and the press reveals it\n' >&2; fi; if printf '%s\n' "$ui" | grep -q '✓.*caps the count-row control at one page when more than a page is left' && printf '%s\n' "$ui" | grep -q '✓.*keeps the older control usable when a page cannot be read'; then n=$((n+1)); else printf 'northstar leg failed: the paging controls stay usable\n' >&2; fi; if test -s docs/evidence/2026-12-10/reach-the-older-captures/ui-timeline.png; then n=$((n+1)); else printf 'northstar leg failed: the shipped screenshot is missing\n' >&2; fi; echo "$n"; test "$n" -eq 7` → one number on stdout, exit 0 only when the count equals the target
  (anchors itself to the repo root and prints `0` with a non-zero status when it cannot find
  it; each Rust leg requires `test result: ok. 1 passed; 0 failed` for the exact test name,
  and the four UI legs run `e2e/timeline.spec.ts` through the Playwright harness rather than
  grepping source, so a leg reads held only when the production build actually paged; the
  workspace needs `shell/ui` dependencies installed (`pnpm --dir shell/ui install`) and the
  Chromium binary fetched (`pnpm --dir shell/ui exec playwright install chromium` — package
  installation does not download browsers), and a
  leg that fails is named on stderr, so a short count says which guarantee broke)
- **Target:** 7
- **Last measured:** 7 — 2026-12-30

## 3. Requirements

- [x] R1 — When a caller asks the timeline for a page, the shell shall pass that page's offset
  to the store, and an absent offset shall mean the first page. · evidence:
  docs/evidence/2026-12-10/reach-the-older-captures/R1.md
  - Serves: no caller can ask the timeline for capture 1001.
  - Gate: `cd shell/src-tauri && cargo test --lib timeline::tests::the_query_carries_the_offset_it_was_asked_for` → `1 passed`
- [x] R2 — When the person asks for older captures at the end of the list, the timeline window
  shall fetch the next page with the offset already loaded and append it to what is on screen;
  a page that comes back shorter than it asked for shall end the list instead of asking again.
  · evidence: docs/evidence/2026-12-10/reach-the-older-captures/R2.md
  - Serves: the window stops at the newest thousand and offers no way past them.
  - Gate: `cd shell/ui && pnpm exec playwright test e2e/timeline.spec.ts -g "loads the next page"` → `1 passed`
- [x] R3 — While the store holds more rows than the window has loaded, the window shall state
  how many are left and offer the control that loads them; once every row is loaded, that line
  shall say the count covers every capture.
  · evidence: docs/evidence/2026-12-10/reach-the-older-captures/R3.md
  - Serves: "Counts cover the newest 1000 of 1432 captures." with nothing to click.
  - Gate: `cd shell/ui && pnpm exec playwright test e2e/timeline.spec.ts -g "says how many are left"` → `1 passed`
- [x] R4 — The PRD shall show the timeline holding captures older than its first page.
  · evidence: docs/evidence/2026-12-10/reach-the-older-captures/R4.md
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-10/reach-the-older-captures/ui-timeline.png` → exit 0

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS` (the same commands are in
`AGENTS.md` §4). R1 is Rust and names its own `cargo test --lib`. R2 and R3 are the React view,
which the baseline gate does not compile, and the repository already ships the harness that
does: `shell/ui/e2e` boots the production build through `vite preview` and drives a real
Chromium page, with `window.__TAURI_INTERNALS__.invoke` stubbed so the view reads a store of
more than one page. `pnpm --dir shell/ui build` (`tsc --noEmit` plus `vite build`) is part of
that run, so a type error fails the same gate.

## 4. Visual

![The timeline past its first page, with the line that says how many captures are left](docs/evidence/2026-12-10/reach-the-older-captures/ui-timeline.png)

The window scrolled past the first page: day headers older than the newest thousand, and the
state line reading "every capture" once the store is exhausted. Captured from the shipping
window with a store seeded past one page — the browser has no Rust store, so the `timeline`
group of `capture-design-screens.mjs` seeds one through the same
`__TAURI_INTERNALS__.invoke` boundary the e2e harness stubs — and the same image goes under
`## Proof` in the pull request.

## 5. Out of scope

- A store-side text search. The filter box keeps comparing the rows the window holds; once
  every row can be loaded it reaches them, and a `LIKE` filter over the index is its own
  feature.
- `capture_store_stats` reading every row (`i64::MAX`, `capture_store.rs:1144-1148`) purely to
  count them. It is the count this feature displays, and its cost is its own reading.
- Any other surface that lists captures: the panel's context row, the tray counts, and the
  timeline's per-scope card counts keep what they do.
- Changing `LOAD_LIMIT`, `THUMB_LIMIT`, `THUMB_MAX_PX`, `RENDER_STEP` or the thumbnail cache.
- Loading on scroll momentum. Older rows arrive when a person presses the control, which is
  the idiom the window already has.
- Re-sorting, re-grouping, or re-designing the day headers and capture cards.

## 6. History

- 2026-12-10 — PRD written. The timeline stops at the newest thousand rows: the query has no
  offset to ask with and the window never asks twice.
- 2026-12-10 — R1 done: `TimelineQuery.offset` reaches `TimelineFilter.offset` instead of the
  hard-coded zero, so the store's `LIMIT ?4 OFFSET ?5` is now reachable from the desktop
  path. The window does not page yet — R2 owns the ask.
- 2026-12-10 — R2 done: the window asks for the next page at the offset it already holds when
  the person reaches the end of the loaded rows, appends it, and stops on a page shorter than
  it asked for. R3 owns the line that says how many are left.
- 2026-12-10 — R3 done: the count line names the rows still on disk and carries the control
  that loads them, and says the count covers every capture once the store is exhausted. R4
  owns the image.
- 2026-12-10 — R4 done: the timeline is shown past its first page — the count line before and
  after the older page is read, beside `Mon · Nov 30` and `Capture 1000` … `Capture 1008`, rows
  the newest thousand did not hold. The image comes from a new `timeline` group in
  `capture-design-screens.mjs`, which seeds the store through the invoke boundary the e2e
  harness already stubs.
- 2026-12-10 — status set to `Implemented`: the record now says what merged, not what was ready to merge.
- 2026-12-15 — northstar added: the seven reach guarantees — the query carries its offset, an
  absent offset stays page one, the filter's offset reaches `LIMIT ?4 OFFSET ?5`, the window
  asks at the offset it holds, a short page ends the list, the count line names what is left
  and loads it, and the shipped screenshot exists — all hold, measured `7` against target
  `7`.
- 2026-12-20 — measured `7` against target `7`; evidence in
  `docs/evidence/2026-12-20/reach-the-older-captures/northstar.md`. The audit of the paging
  path found the count line kept the pre-delete total after a capture was deleted from the
  viewer, leaving a false "older captures on disk" line and a dead Load control once the list
  was exhausted; the viewer now refreshes the store stats and a regression test pins it.
- 2026-12-23 — measured `7` against target `7`; evidence in
  `docs/evidence/2026-12-23/reach-the-older-captures/northstar.md`. The audit found the end-of-list
  "Load older captures" control still offered on a store whose first page was exactly full
  (1000 rows) and held every row, contradicting the count line's "every one of your 1000
  captures"; the control now follows the store count and the exhausted flag, with a regression
  test in `shell/ui/e2e/timeline.spec.ts`.
- 2026-12-23 — answered nova-ruoxi's non-blocking review on PR #228: the store's paged
  statement now tie-breaks equal timestamps on `capture_id` (new Rust regression test), the
  count-row load reveals every row of the page it just read, a reload ignores a stale page
  that resolves after the store was cleared (new Playwright regression), the screenshot
  anchor is timezone-independent, and the northstar command runs the real Rust/Playwright
  tests instead of grepping source strings.
- 2026-12-23 — answered nova-ruoxi's review on PR #234: reload's own `timeline_list` and
  stats handlers now check the same generation as `loadOlder` (and a clear bumps it before
  requesting the reload), older-page dedup/reveal reads the latest rows instead of the
  press-time closure, the paged order has a `(ts DESC, capture_id DESC)` composite index with
  a query-plan regression test, and the northstar prerequisites now name
  `playwright install chromium` explicitly.
- 2026-12-30 — measured `7` against target `7`; evidence in
  `docs/evidence/2026-12-30/reach-the-older-captures/northstar.md`. The audit found that with
  a text filter active the count line and load control compared the filtered rows against
  the whole store, claiming unfiltered older captures were on disk and offering a control
  that paged matches under the wrong count; the count line and control now describe
  matching captures, with a regression test in `shell/ui/e2e/timeline.spec.ts`.
