# Northstar — trim-the-capture-store

- **Requirement:** `measure` job — the northstar was due a measurement (last recorded 2026-12-15).
- **Metric:** Count of the feature's five retention and quota guarantees that hold: settings default to keep everything under a 5 GiB cap, a retention window selects only older unpinned captures, the planner trims the oldest until the store fits, trim deletes the planned files and reports their ids, and an insert trims to the policy while keeping the new capture
- **Target:** 5

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) && cd "$root" && list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" && for t in settings::tests::retention_defaults_keep_everything_under_a_five_gib_cap capture_store::tests::a_retention_window_selects_only_older_unpinned_captures capture_store::tests::the_planner_trims_the_oldest_until_the_store_fits capture_store::tests::trim_deletes_the_planned_files_and_reports_the_ids capture_store::tests::an_insert_trims_what_the_policy_selects; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); fi; done; echo "$n"; test "$n" -eq 5
```

## Output

```text
5
```

Exit status `0`.

## Verdict

PASS — measured `5` against target `5` on 2026-12-19.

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
- Green: `SettingsWindow` now re-reads `capture_store_stats` on window `focus`.
  `pnpm --dir shell/ui exec playwright test e2e/store-policy.spec.ts` → `11 passed (4.8s)`.

## Gate

```text
129 passed, 10 warnings in 23.15s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 349 passed
GATE: PASS
```
