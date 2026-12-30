# Northstar — trim-the-capture-store

- **Requirement:** `measure` job — the northstar was due a measurement (last recorded 2026-12-15).
- **Metric:** Count of the feature's six working guarantees that hold: settings default to keep everything under a 5 GiB cap, a retention window selects only older unpinned captures, the planner trims the oldest until the store fits, trim deletes the planned files and reports their ids, an insert trims to the policy while keeping the new capture, and the Settings `Local store` row re-reads the trimmed store when the shell reports its window focused
- **Target:** 6

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) && cd "$root" && list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" && for t in settings::tests::retention_defaults_keep_everything_under_a_five_gib_cap capture_store::tests::a_retention_window_selects_only_older_unpinned_captures capture_store::tests::the_planner_trims_the_oldest_until_the_store_fits capture_store::tests::trim_deletes_the_planned_files_and_reports_the_ids capture_store::tests::an_insert_trims_what_the_policy_selects; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet -- --exact "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); fi; done; spec=shell/ui/e2e/store-policy.spec.ts; if grep -qF 're-reads the store size when the window regains focus' "$spec" && grep -qF 'tauri://focus' "$spec" && grep -qF '1.0 GB of 5.0 GB across 1 capture' "$spec"; then n=$((n+1)); fi; echo "$n"; test "$n" -eq 6
```

## Output

```text
6
```

Exit status `0`.

## Verdict

PASS — measured `6` against target `6` on 2026-12-19.

## Refinement check (user-visible path)

At target, the run audited the feature's visible surface: the Settings `Local store` row
(cap field, `Keep captures` picker, `Delete all…`, `Review captures →`) and the tray's
`last_trim` line. Every control is wired to a shell command and covered by
`shell/ui/e2e/store-policy.spec.ts`, but the row's size read-out had one stale path: it
fetched `capture_store_stats` only on mount and after `Delete all…`. Because a capture's
insert trims the store while the Settings window sits in the background (and the tray can
forget a day), the row kept showing the store size from when the window opened.

- Red: the new e2e test `re-reads the store size when the window regains focus` failed
  before the change — after the stubbed shell reported a trimmed store, the row still read
  `"2.0 GB of 5.0 GB across 2 captures · encrypted at rest."` instead of `1 capture`.
- Green: `SettingsWindow` re-reads `capture_store_stats` when the shell reports the window
  focused. `pnpm --dir shell/ui exec playwright test e2e/store-policy.spec.ts` → `11 passed (4.9s)`.

### Review response (PR #184, nova-ruoxi on `476c3ff`)

- `refreshStats` is now a `useCallback(..., [])` and the listener effect depends on it, so
  the handler registered once never reads a stale closure (finding 1).
- The listener is Tauri's `tauri://focus` (emitted by `WindowEvent::Focused`) instead of
  DOM `focus`, so a title-bar click that never hands the webview focus still refreshes the
  row. The e2e harness now records `plugin:event|listen` and delivers `tauri://focus`, and
  the test waits for that subscription before emitting it (finding 2).
- The northstar gained the UI path as a sixth leg and the Cargo legs run `-- --exact`, so
  a longer test name cannot inflate a leg and drop the count (findings 3 and 5).
- Finding 4 (`1024 ** 3` vs `GIB`): the callback runs in the browser page, where the
  Node-side `GIB` is not in scope; a comment now says so rather than breaking the test.

### Review response (PR #186, nova-ruoxi on `7379a88`)

- Finding 5 (later, trim northstar sixth leg): on 2026-12-20 the sixth leg was tightened
  to run the shipping Playwright focus test instead of grepping the spec, and the Cargo
  legs were changed to run with `-- --exact`. On 2026-12-22 that tightened command was
  recorded with its own measurement in
  `docs/evidence/2026-12-22/trim-the-capture-store/northstar.md`. The command block above
  is the 2026-12-20 rewrite (the 2026-12-19 run recorded five Cargo legs without `--exact`
  and target `5`); it is not the exact command that produced the 19th's number.

## Gate

```text
129 passed, 10 warnings in 22.81s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 349 passed
GATE: PASS
```
