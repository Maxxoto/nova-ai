# northstar — trim-the-capture-store

- **Date:** 2026-12-15
- **Metric:** Count of the feature's five retention and quota guarantees that hold: settings default to keep everything under a 5 GiB cap, a retention window selects only older unpinned captures, the planner trims the oldest until the store fits, trim deletes the planned files and reports their ids, and an insert trims to the policy while keeping the new capture
- **Target:** 5

## Command

```bash
n=0; root=$(git rev-parse --show-toplevel) && cd "$root" && list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" && for t in settings::tests::retention_defaults_keep_everything_under_a_five_gib_cap capture_store::tests::a_retention_window_selects_only_older_unpinned_captures capture_store::tests::the_planner_trims_the_oldest_until_the_store_fits capture_store::tests::trim_deletes_the_planned_files_and_reports_the_ids capture_store::tests::an_insert_trims_what_the_policy_selects; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t") && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); fi; done; echo "$n"; test "$n" -eq 5
```

## Output

```
5
```

Exit status: 0

## Verdict

PASS — measured `5` against the target `5`.
