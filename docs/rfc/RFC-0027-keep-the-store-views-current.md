# RFC-0027 — Refresh store-backed windows when they regain focus

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-0002](RFC-0002-platform-shell.md) (Platform Shell & Lifecycle) — this RFC refines how the shell's ordinary windows re-read the capture store
- **Relates to:** [RFC-0003](RFC-0003-screen-capture.md) (the capture store these views read) · [RFC-0011](RFC-0011-memory-surface-and-input.md) (§D4, the Settings Memory section) · [RFC-0021](RFC-0021-capture-text-search.md) (the timeline query that renders the store page)
- **Covers (PRD):** [`docs/prd/keep-the-store-views-current.md`](../prd/keep-the-store-views-current.md)
- **Measured on:** macOS 26.0.1 (25A362), Apple M4 — this tree at `origin/stage` `771fb477`, the Settings/Timeline UI specs and QA issues #226 and #294
- **Milestone:** post-M3 — a repair to windows that already promise to show the local store

---

## 1. Summary

The Settings and Timeline windows snapshot the capture store when they load and do not re-read it consistently when the window regains focus. Settings refreshes its store size and permission rows on `tauri://focus` (`shell/ui/src/components/settings/SettingsWindow.tsx:1283-1286`), but the listener never bumps the `memoryKey` that makes `MemorySection` re-read (`SettingsWindow.tsx:1173`, `:1958`; `MemorySection.tsx:98-100`). Timeline registers no focus listener at all, and its stats effect depends only on `reloadKey` (`TimelineView.tsx:333`), while its rows effect also depends on `queryText` (`:319`):

```
$ grep -n "tauri://focus\|refreshStats();\|refreshPermissions();" shell/ui/src/components/settings/SettingsWindow.tsx
1283:      const unsubscribe = await listenTauri("tauri://focus", () => {
1285:          refreshStats();
1286:          refreshPermissions();
$ grep -n "listenTauri\|}, \[demo, isTauri, reloadKey" shell/ui/src/components/timeline/TimelineView.tsx
333:  }, [demo, isTauri, reloadKey]);
```

QA issue #226 reproduced the first: after Timeline cleared the local store, an open Settings window refreshed to `No captures yet.` but its Memory row still printed `cap_01MAFGMYB02WVSDVREBDVJHHW9` until the window was closed and reopened. QA issue #294 reproduced the second: a capture saved while Timeline was open left `STORE → Captures` at 26; typing a filter found the 27th capture, clearing the filter rendered 27 cards, and the `STORE` card still said 26. The decision: both windows re-read the store when they regain focus, and Timeline re-reads its store stats in the same pass as its rows so its counts and cards are from one store state.

## 2. Motivation

- **A user who returns to a window is shown a state the store no longer has.** Settings shows a deleted capture id after the store was cleared elsewhere (QA #226); Timeline shows 26 captures when 27 exist (QA #294). The user has to close and reopen, or type and clear a filter, to make the window honest.
- **A single window can contradict itself.** Timeline renders the `STORE` card from `stats` and the `CAPTURES BY SCOPE` caption from `rows` (`TimelineView.tsx:82-126`); because stats only refetches on `reloadKey`, a new capture plus a filter change renders 27 cards beside a 26-capture total.
- **The existing focus seam is already trusted.** Settings already uses `tauri://focus` for the store size and permission rows, and `trim-the-capture-store`'s evidence pins that focus re-read; leaving Memory out is an omission, not a different design.
- **Every focus event is local and cheap.** Both commands (`capture_store_stats`, `memory_list`) already exist and are read-only; re-reading when the user brings a window forward costs one local query, not a background poll.

## 3. Scope

### In

1. Settings' `tauri://focus` listener bumps `memoryKey` so the mounted Memory section re-reads `memory_list` and `memory_archived_list` beside the store stats and permissions it already refreshes. `MemorySection` gains a per-refresh generation guard so a focus-triggered read cannot be overwritten by an earlier in-flight answer.
2. Timeline subscribes to `tauri://focus` and re-reads the current page (`timeline_list` with the active filter and its limit) and the store stats together.
3. Timeline refreshes `capture_store_stats` whenever its rows reload for a filter change, reusing the existing `generationRef` request guard for both rows and stats so a stale stats answer cannot overwrite a newer one. One refresh pass takes one `generationRef` increment before issuing both requests, and both responses check that same captured generation, so a filter change does not bump the ref twice and drop its own rows page.
4. Playwright gates for both behaviours in a new `shell/ui/tests/store-views.spec.ts`, using the existing `plugin:event|listen` / `__emitTauri` stub pattern from `settings-controls.spec.ts` and `search-key.spec.ts`: the Timeline spec changes the filter for one case and emits `tauri://focus` through `__emitTauri` for the on-focus case, so both halves of R2 are gated; plus one committed visual proof of the Timeline's agreeing counts.

### Out

- **A new shell event for every store mutation** — a `captures:changed` event would need a Rust emit site in every insert/delete/trim path and a subscription in every view; focus re-read already covers the observed QA paths, and an event can be added later if a background window must update while unfocused.
- **Polling the store on a timer** — a timer spends battery while the window is open and still shows a stale count between ticks.
- **Changing the store commands, their filters, or the memory-sweep semantics** — RFC-0003, RFC-0011 and RFC-0021 own those; this RFC only decides when the views re-read.
- **Redesigning the Settings or Timeline layout** — no new controls, labels or sections; the existing rows and cards simply show current data.
- **Live updates to the result panel or tray counts** — those surfaces have their own event paths (`panel:*`, tray refresh in `lib.rs`) and are not covered by the QA evidence for these windows.

## 4. Detailed Design

### 4.1 What the system does today

- Settings registers one `tauri://focus` listener (`SettingsWindow.tsx:1283-1286`) that calls `refreshStats()` and `refreshPermissions()`. `memoryKey` is only bumped inside `handleDeleteAll` after a clear initiated from Settings itself (`SettingsWindow.tsx:1545-1560`), and is passed to `<MemorySection refreshKey={memoryKey} />` at `:1958`. `MemorySection` re-runs `refresh(query)` when `refreshKey` changes (`MemorySection.tsx:98-100`), so a clear from Timeline never reaches it.
- Timeline has no `listenTauri` subscription. Its row effect (`TimelineView.tsx:285-319`) depends on `[demo, isTauri, reloadKey, queryText]`; its stats effect (`:322-333`) depends only on `[demo, isTauri, reloadKey]`. A filter change therefore re-reads rows but leaves `stats` at the mount-time value, and a focus event from another window does nothing.
- Timeline already has a `generationRef` guard (`TimelineView.tsx:256-262`): each row reload increments it (`:280`), the list result is applied only when the generation is still current (`:295`), and paging reuses it (`:404-415`). The stats effect has only an `active` cleanup flag (`:322-333`), so extending stats with the same generation is a reuse, not a new mechanism.
- `MemorySection` has no generation guard today (`MemorySection.tsx:82-101`): each `refresh(query)` promise applies its result unconditionally. Adding the focus-triggered refresh therefore introduces a per-refresh generation counter there, in §3 scope.
- `StatsRow` derives the `STORE` card from `stats` and the `CAPTURES BY SCOPE` caption from `stats.count` and the loaded `rows` (`TimelineView.tsx:82-126`). When those inputs come from different moments, the card says 26 and the caption says 27.
- `listenTauri` (`shell/ui/src/tauri.ts:34-56`) is the existing event subscription helper; outside Tauri or in a test that does not stub `plugin:event|listen` it resolves to a no-op.
- The result panel is non-activating, and the shell has no path that shows it activating: `panel_style_policy` sets `nonactivating: true` (`shell/src-tauri/src/panel.rs:271-279`), `apply_macos_panel_style` sets `NS_STYLE_NONACTIVATING` (`:343-388`) and swaps in `RuoxiPanel`, whose `canBecomeKeyWindow`/`canBecomeMainWindow` return false (`:281-311`); `panel::show` (`:627-650`) reaches `show_panel_style`, which calls `orderFrontRegardless` (`:596`) and never `set_focus`. The panel window is built only under `#[cfg(target_os = "macos")]` (`shell/src-tauri/src/lib.rs:339-361`) with `.focused(false)`, and the unit test `panel_click_never_activates_or_steals_focus` (`panel.rs:1424`) asserts the policy.

### 4.2 The decision

Both store-backed windows subscribe to the existing `tauri://focus` event and re-read their store-backed sections, and Timeline's store stats are re-read in the same effect pass as its rows for every filter/page reload.

| Option | Cost | Why rejected |
| --- | --- | --- |
| Add a shell `captures:changed` event emitted from every store mutation | A new emit site in insert, delete-all, delete-day, delete-one and trim, plus shared constants and Rust tests | Focus re-read already fixes both observed QA paths with UI-only changes; an event is justified only when an unfocused window must update live, which no requirement here asks for |
| Poll the store every few seconds while a window is open | Repeated SQLite queries, battery cost, and a visible stale window between polls | The user looks at a window after focusing it; the focus event is the exact moment the view must be true |
| Add a Refresh button to Settings and Timeline | New control and a step the user must remember | The window should not require a manual action to stop lying; no design change is needed |
| Derive the `STORE` card from the loaded rows | No extra stats request | Timeline only loads the newest page (`LOAD_LIMIT`), so rows.length undercounts the store and would lie for stores larger than one page |
| Only bump Settings `memoryKey` and leave Timeline's stats effect as is | Smallest diff | QA #294's 27-card / 26-count disagreement remains after a filter change, and a new capture still never appears until a filter is typed and cleared |
| Close and reopen the windows after every store change | No code | Shifts the cost to the user and contradicts the window's promise to show the local store |

### 4.3 Measurement protocol

The decision is measured by Playwright on the production build (`pnpm --dir shell/ui build` then the configured `vite preview` server), with stubbed Tauri invokes that model a store changing while a window is open. Before the change, the Settings focus test loads a memory row citing `cap_del_01`, mutates the stub so the next `memory_list` returns `[deleted-capture]`, emits `tauri://focus`, and asserts the row still shows the old id. The Timeline test starts at 26 captures, makes the stub report 27 on the next read, emits focus, then types and clears a filter, and asserts cards, the `CAPTURES BY SCOPE` caption and the `STORE` card all read 27. After the change both tests pass. The committed image is the visual proof of the Timeline half.

### 4.4 Packaging

No new dependency, crate feature or bundled artifact. The change is TypeScript in `shell/ui/src/` and tests under `shell/ui/tests/`, included in the existing desktop UI build.

### 4.5 Rollback

Reverting the UI commit restores the previous snapshot-on-mount behaviour in both windows; no persisted setting, schema or shell command changes, so there is no migration to undo.

## 5. Interfaces and data structures

- `tauri://focus` — existing Tauri window-focus event; no new event name.
- `SettingsWindow` — existing `memoryKey` counter now also incremented by the focus listener; `MemorySection` already accepts `refreshKey`.
- `TimelineView` — existing `reloadKey` / `queryText` dependencies extended with a `tauri://focus` subscription; `capture_store_stats` refetched in the same reload pass as `timeline_list`.
- `shell/ui/tests/store-views.spec.ts` — new Playwright spec covering Settings Memory focus refresh and Timeline focus/filter refresh.
- `docs/evidence/2026-12-24/keep-the-store-views-current/ui-store-views.png` — committed visual proof of the Timeline showing agreeing counts.

## 6. Risks and failure modes

| Risk | How it shows up | Mitigation |
| --- | --- | --- |
| A focus event arrives while a text query response is in flight, and an older response overwrites the newer page | Filter text and cards disagree after returning to the window | Timeline reuses its existing `generationRef` (`TimelineView.tsx:256-262`) for both rows and stats reloads; one increment per refresh pass is captured by both requests (never one per effect), so a filter change does not double-increment and drop its own rows page. `MemorySection` introduces a per-refresh generation counter (§3) so only the newest generation applies |
| The focus listener is registered twice or leaks after unmount | Multiple `memory_list` or `timeline_list` calls per focus, or a warning after closing | Follow the existing `listenTauri` async cleanup pattern in `SettingsWindow.tsx:1283-1296`, unsubscribing if unmounted before subscription resolves |
| Stats and rows are fetched separately and still resolve from different store moments | `STORE` card and caption disagree during a capture insert | Trigger both reads from the same effect pass (same filter/reload state) and let the same generation guard apply both; a momentary difference during the two promises is resolved by the second result landing, and the test asserts the settled state |
| A focus stub in tests is absent outside Tauri | No listener registered in browser preview | `listenTauri` already returns a no-op when the Tauri internals are missing (`shell/ui/src/tauri.ts:34-56`) |

## 7. Open questions

1. Should a future change emit a live `captures:changed` event so an unfocused Timeline updates while another window captures? — not blocking; the owner can ask for it after this proposal lands.
2. Should a capture saved while Timeline stays focused update live? The result panel is non-activating (`panel::show` calls `orderFrontRegardless` without taking focus, `panel.rs:596`, `:627-650`; the panel is macOS-only, `lib.rs:339-361`), so `tauri://focus` does not fire; R2 refreshes on the next focus regain or filter change, and live stays-focused updates are out of scope.

## 8. Dependencies

| Dependency | Kind | Version or pin | Why |
| --- | --- | --- | --- |
| `tauri://focus` | shell event | existing Tauri runtime event | The focus signal Settings already uses |
| `capture_store_stats` | shell command | existing in `shell/src-tauri/src/capture_store.rs` | Store totals the Timeline card reads |
| `memory_list` / `memory_archived_list` | shell commands | existing in `shell/src-tauri/src/memory.rs` | Memory rows the Settings section reads |
| Playwright | test tool | pinned `@playwright/test` 1.62.1 in `shell/ui/package.json` | Runs the UI gates |
| [RFC-0011](RFC-0011-memory-surface-and-input.md) | RFC | implemented | Owns the Settings Memory section |

## 9. Acceptance mapping

| RFC section | Decision | PRD requirement | Gate |
| --- | --- | --- | --- |
| §4.2 | Settings focus refreshes Memory beside stats and permissions | `R1` | `pnpm --dir shell/ui exec playwright test tests/store-views.spec.ts --grep "Settings memory re-reads the swept refs when the window regains focus"` → `1 passed` |
| §4.2 | Timeline refetches rows and stats on focus and filter change | `R2` | `pnpm --dir shell/ui exec playwright test tests/store-views.spec.ts --grep "Timeline keeps its store count and cards in step on focus and filter change"` → `1 passed` |
| §4.3 | Committed visual proof of the agreeing Timeline | `R3` | `test -s docs/evidence/2026-12-24/keep-the-store-views-current/ui-store-views.png` → exit 0 |

## 10. Milestone alignment

Post-M3 refinement: it repairs two shipped surfaces (Settings Memory and Timeline store counts) before any new feature builds on them, and unblocks trust in the store views that `find-a-capture-by-its-text` and `mark-deleted-capture-refs` already promise.

## 11. Changelog

- 2026-12-24 — RFC written.
- 2026-12-24 — review clarification: confirmed Timeline's existing `generationRef` (`TimelineView.tsx:256-262`), scoped a `MemorySection` generation guard, and recorded the stays-focused focus assumption.
- 2026-12-24 — review follow-up: cited the non-activating panel facts (`panel.rs:271-279`, `:281-311`, `:343-388`, `:596`, `:627-650`; `lib.rs:339-361`), specified one `generationRef` increment per refresh pass captured by both requests, and named both halves of the R2 gate with `tauri://focus` driven via `__emitTauri`.
