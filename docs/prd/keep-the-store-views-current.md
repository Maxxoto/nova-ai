---
feature: keep-the-store-views-current
branch: feat/keep-the-store-views-current
base: stage
rfc: docs/rfc/RFC-0027-keep-the-store-views-current.md
surface: ui
visual: true
order: 265
depends: []
---

# Keep the store views current

- **Owner:** Maxxoto
- **Status:** Proposed — awaiting review
- **Refs:** QA issue #226 (`settings memory list keeps a deleted capture id after a
  timeline clear`) · QA issue #294 (`timeline STORE count stays stale after a new
  capture while open`) · `shell/ui/src/components/settings/SettingsWindow.tsx:1173`
  (`memoryKey`), `:1283-1286` (focus listener refreshes stats and permissions only),
  `:1958` (`MemorySection` receives `memoryKey`) · `shell/ui/src/components/settings/MemorySection.tsx:98-100`
  (re-reads when `refreshKey` changes) · `shell/ui/src/components/timeline/TimelineView.tsx:319`
  (rows effect includes `queryText`), `:333` (stats effect only `reloadKey`),
  `:123-126` (caption built from `stats.count`) · RFC-0027

## 1. Problem

Both Settings and Timeline promise to show the local capture store, but they keep the
snapshot they loaded when opened. Two reproduced QA runs show the cost:

1. **Settings → Memory keeps a deleted capture id.** QA issue #226 cleared the store from
   the Timeline, then brought the already-open Settings window forward. The Local store row
   said `No captures yet.`, while the Memory row still showed
   `cap_01MAFGMYB02WVSDVREBDVJHHW9` until Settings was closed and reopened. The focus
   listener refreshes stats and permissions, but not the Memory list:

```
$ grep -n "const unsubscribe = await listenTauri(\"tauri://focus\"" -A 4 shell/ui/src/components/settings/SettingsWindow.tsx
1283:      const unsubscribe = await listenTauri("tauri://focus", () => {
1284:        if (!cancelled) {
1285:          refreshStats();
1286:          refreshPermissions();
```

2. **Timeline shows a stale store count beside fresh cards.** QA issue #294 saved a new
   capture while Timeline was open: `STORE → Captures` stayed at 26, the new capture did not
   appear, and searching then clearing the filter rendered 27 cards while the `STORE` card
   still said 26. Timeline never listens for focus, and its stats effect does not depend on
   the query that reloads its rows:

```
$ grep -n "}, \[demo, isTauri, reloadKey" shell/ui/src/components/timeline/TimelineView.tsx
333:  }, [demo, isTauri, reloadKey]);
$ grep -n "}, \[demo, isTauri, reloadKey, queryText\]" shell/ui/src/components/timeline/TimelineView.tsx
319:  }, [demo, isTauri, reloadKey, queryText]);
```

The caption is built from `stats.count` (`TimelineView.tsx:123-126`) while cards come from
`rows`, so the same screen both counts 27 captures and claims the store holds 26.

Cost: a person who clears captures for privacy still reads a deleted capture id in Settings,
and a person who captures something new still reads the old count in Timeline until they
find a workaround (close/reopen the window, or type and clear a filter). The views are the
proof of the local store, and they disagree with it.

## 2. Solution

Treat window focus as the store-refresh seam in both views. When Settings regains focus, its
existing focus handler bumps the Memory section's refresh key beside the store stats and
permissions it already refreshes, so swept refs and current store size appear without
reopening. Timeline subscribes to the same `tauri://focus` event, re-reads the current page
and the store stats together, and re-reads stats in the same pass as rows whenever the text
filter changes, so the `STORE` card, the `CAPTURES BY SCOPE` caption and the rendered cards
all describe one store state. RFC-0027 records the seam and why a new shell event is not
needed for these paths.

| Rejected | Reason |
| --- | --- |
| Add a new shell `captures:changed` event for every insert, delete and trim | Focus re-read already fixes both reproduced paths with UI-only changes; an event adds Rust emit sites and tests for a live-unfocused refresh no requirement asks for |
| Poll the store on a timer | Spends battery while the window is open and still shows a stale count between ticks |
| Add a Refresh button to Settings and Timeline | Adds a step the user must remember; the window should already be truthful when focused |
| Derive the `STORE` card from the loaded rows | Timeline loads one newest page, so the card would undercount stores larger than a page |
| Fix only Settings Memory and leave Timeline as is | QA #294 still shows 27 cards beside a 26-capture store after a filter change |

## Northstar

- **Metric:** Count of the three end-to-end guarantees that hold: Settings Memory re-reads swept refs on focus, Timeline re-reads rows and store stats on focus and filter changes so counts and cards agree, and the committed capture shows the agreeing Timeline
- **Command:** `bash scripts/northstar/keep-the-store-views-current.sh` → one number on stdout, exit 0 only when the count equals the target
- **Target:** 3
- **Last measured:** 3 — 2026-12-31

## 3. Requirements

- [x] R1 — When the Settings window regains focus after the capture store or memory changed
  in another window (for example a Timeline clear marking a deleted capture ref), the Memory
  section shall re-read so the row shows `[deleted-capture]` and the store stats stay
  current, without closing or reopening Settings.
  - Serves: "a person who clears captures for privacy still reads a deleted capture id in
    Settings."
  - Gate: `pnpm --dir shell/ui exec playwright test tests/store-views.spec.ts --grep "Settings memory re-reads the swept refs when the window regains focus"` → `1 passed`
  - Evidence: `docs/evidence/2026-12-24/keep-the-store-views-current/R1.md`
- [x] R2 — When the Timeline window regains focus after a capture was saved elsewhere, or
  its text filter changes, it shall re-read the current rows and the store stats together
  so the `STORE` card, the `CAPTURES BY SCOPE` caption and the rendered cards agree, and a
  capture saved elsewhere appears on focus without typing and clearing a filter. This
  relies on `tauri://focus`: the result panel is non-activating (`shell/src-tauri/src/panel.rs:596`,
  `orderFrontRegardless`; see §5), so a hotkey capture saved while Timeline stays focused
  fires no focus event and appears only on the next focus regain or filter change. The gate
  spec drives both halves through the existing `plugin:event|listen` / `__emitTauri` stub:
  one case changes the text filter, and one emits `tauri://focus` on an unchanged filter, so
  the on-focus half cannot ship ungated. A second case holds an older in-flight refresh until
  after a newer one lands and asserts the newer cards, `STORE` count and scope caption win.
  - Serves: "a person who captures something new still reads the old count in Timeline until
    they find a workaround."
  - Gate: `pnpm --dir shell/ui exec playwright test tests/store-views.spec.ts --grep "Timeline store views:"` → `2 passed`
  - Evidence: `docs/evidence/2026-12-24/keep-the-store-views-current/R2.md`
- [x] R3 — The PRD shall show the Timeline with its `STORE` card, scope caption and cards
  agreeing after a capture arrives while the window is open.
  - Serves: a review of a visual change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-24/keep-the-store-views-current/ui-store-views.png` → exit 0
  - Evidence: `docs/evidence/2026-12-24/keep-the-store-views-current/R3.md`

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. R1 and R2 touch the UI
and name their Playwright gates above; `pnpm --dir shell/ui build` must also pass, and the
R3 image is captured from the built UI after the change.

## 4. Visual

![The Timeline with its STORE card, scope caption and capture cards agreeing after a new capture](docs/evidence/2026-12-24/keep-the-store-views-current/ui-store-views.png)

## 5. Out of scope

- A live `captures:changed` shell event that updates an unfocused window in the background —
  focus refresh covers the reproduced paths; a later PRD can add the event if live updates
  are wanted.
- A capture saved while Timeline stays focused with no filter change — `tauri://focus` does
  not fire because the result panel is non-activating: `panel::show` orders it front with
  `orderFrontRegardless` (`shell/src-tauri/src/panel.rs:596`, `:627-650`) and never calls
  `set_focus`, `apply_macos_panel_style` sets `NS_STYLE_NONACTIVATING` (`:343-388`), the
  panel is built only on macOS (`shell/src-tauri/src/lib.rs:339-361`) with `.focused(false)`,
  and `panel_click_never_activates_or_steals_focus` (`panel.rs:1424`) asserts the policy; the
  next focus regain or filter change picks it up.
- Background polling of the store.
- Changing capture-store commands, trim policy, or the memory sweep semantics.
- Redesigning the Settings or Timeline layout, copy, or controls.
- Refreshing the result panel or tray counts, which have their own event paths.

## 6. History

- 2026-12-24 — PRD written.
- 2026-12-24 — review clarification: scoped R2 to the `tauri://focus` seam and recorded that a
  capture saved while Timeline stays focused does not fire it.
- 2026-12-24 — review follow-up: cited the non-activating shell facts behind the stays-focused
  exclusion (`shell/src-tauri/src/panel.rs:596`, `:343-388`, `lib.rs:339-361`, `panel.rs:1424`) and renamed the R2
  gate to name both halves, with the spec emitting `tauri://focus` through `__emitTauri`.
- 2026-12-24 — R1 implemented: Settings focus bumps `memoryKey` so Memory re-reads, with a per-refresh
  generation guard in `MemorySection`; evidence `docs/evidence/2026-12-24/keep-the-store-views-current/R1.md`.
- 2026-12-24 — R2 implemented: Timeline subscribes to `tauri://focus` and re-reads rows and store stats
  in one generation-guarded pass, with stats refreshed on filter changes; evidence
  `docs/evidence/2026-12-24/keep-the-store-views-current/R2.md`.
- 2026-12-24 — R3 implemented: added the `store-views` capture group and captured the agreeing
  Timeline after a new capture arrives and the window regains focus; evidence
  `docs/evidence/2026-12-24/keep-the-store-views-current/R3.md`.
- 2026-12-24 — review follow-up: R2 gate now also pins the out-of-order refresh race, replacing the
  fixed sleep with a held-call completion count and asserting the scope caption after release.
- 2026-12-24 — review follow-up: tightened the R2 gate to the `Timeline store views:` test namespace so a third Timeline test cannot silently invalidate the recorded `2 passed` gate.
- 2026-12-24 — northstar measured: added the missing `scripts/northstar/keep-the-store-views-current.sh` command (both `store-views.spec.ts` gates plus the PRD's image link) and recorded `Last measured: 3 — 2026-12-24`; evidence `docs/evidence/2026-12-24/keep-the-store-views-current/northstar.md`.
- 2026-12-31 — northstar measured `3` (target `3`) and audited the focus refresh path: guarded the single-capture delete's `capture_store_stats` confirmation with `generationRef` so a newer focus/filter refresh cannot be overwritten by a late delete count, with a Playwright test that failed before the fix; evidence `docs/evidence/2026-12-31/keep-the-store-views-current/northstar.md`.
