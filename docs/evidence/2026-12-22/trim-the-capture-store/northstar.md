# Northstar — trim-the-capture-store

- **Requirement:** `measure` job — the northstar was due a measurement (last recorded 2026-12-19).
- **Metric:** Count of the feature's eight working guarantees that hold: settings default to keep everything under a 5 GiB cap, a retention window selects only older unpinned captures, the planner trims the oldest until the store fits, trim deletes the planned files and reports their ids, an insert trims to the policy while keeping the new capture, the Settings `Local store` row re-reads the trimmed store when the shell reports its window focused, a saved cap or window trims the store immediately instead of waiting for the next capture, and the row shows the trimmed size once that save resolves
- **Target:** 8

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) && cd "$root" && list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" && for t in settings::tests::retention_defaults_keep_everything_under_a_five_gib_cap capture_store::tests::a_retention_window_selects_only_older_unpinned_captures capture_store::tests::the_planner_trims_the_oldest_until_the_store_fits capture_store::tests::trim_deletes_the_planned_files_and_reports_the_ids capture_store::tests::an_insert_trims_what_the_policy_selects capture_store::tests::a_policy_change_trims_the_store_now; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet -- --exact "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); fi; done; if pnpm --dir shell/ui exec playwright test e2e/store-policy.spec.ts -g 're-reads the store size when the window regains focus' >/dev/null 2>&1; then n=$((n+1)); fi; if pnpm --dir shell/ui exec playwright test e2e/store-policy.spec.ts -g 'trims and re-reads the store when the cap is saved' >/dev/null 2>&1; then n=$((n+1)); fi; echo "$n"; test "$n" -eq 8
```

## Output

```text
8
```

Exit status `0`.

## Verdict

PASS — re-measured `6` against the previous target `6` on 2026-12-22, then landed one
refinement and added its two guarantees as northstar legs, raising the target to `8` and
measuring `8` against it on 2026-12-22.

## Refinement check (user-visible path)

At target, the run audited the feature's visible surface: the Settings `Local store` row
(cap field, `Keep captures` picker, `Delete all…`, `Review captures →`), the tray's
`last_trim` line and both capture paths. Every control was wired, but saving a tighter
storage cap or a shorter `Keep captures` window persisted the settings and left the store
over its own cap until the next capture, and the row kept showing the old count beside the
new cap.

- Shell: `set_settings` now calls `capture_store::trim_on_policy_change` off the IPC thread
  when `quota_gb` or `retention_days` changed, raising the tray's `last_trim` line and
  refreshing the forget line with what the trim took. Red: the new Rust test
  `capture_store::tests::a_policy_change_trims_the_store_now` does not exist (and the helper
  did not exist) before the change. Green: `cd shell/src-tauri && cargo test --lib --quiet
  -- --exact capture_store::tests::a_policy_change_trims_the_store_now` → `1 passed`.
- UI: `SettingsWindow` re-reads `capture_store_stats` once the `set_settings` write
  resolves. Red: with the refresh removed, the new e2e test
  `trims and re-reads the store when the cap is saved` failed with
  `"2.0 GB of 1.0 GB across 2 captures · encrypted at rest."` instead of
  `"1.0 GB of 1.0 GB across 1 capture · encrypted at rest."` Green:
  `pnpm --dir shell/ui exec playwright test e2e/store-policy.spec.ts -g 'trims and re-reads
  the store when the cap is saved'` → `1 passed`.

## Gate

```text
140 passed, 10 warnings in 28.34s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 364 passed
GATE: PASS
```
