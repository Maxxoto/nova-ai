# Northstar — notice-the-trim-in-the-tray

- **Requirement:** `measure` job — the northstar was due a measurement (last recorded 2026-12-20); re-run on 2026-12-23 for the PR #220 review response.
- **Metric:** Count of the feature's four trim-notice guarantees that hold: an insert returns the captures and bytes its trim removed, `trim` still reports the removed ids, the tray renders a trim in words, and every trim entry point — both capture routes and the Settings policy-change route — rewrites the one `last_trim` menu item
- **Target:** 4

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) && cd "$root" && list="$(cd shell/src-tauri && cargo test --lib -- --list)" && for t in capture_store::tests::an_insert_reports_what_its_trim_removed capture_store::tests::trim_deletes_the_planned_files_and_reports_the_ids tray::tests::the_last_trim_reads_in_words; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet -- --exact "$t") && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); fi; done; lib=$(grep -c 'tray::note_trim' shell/src-tauri/src/lib.rs); ovl=$(grep -c 'tray::note_trim' shell/src-tauri/src/overlay.rs); st=$(grep -c 'trim_on_policy_change' shell/src-tauri/src/settings.rs); snt=$(grep -c 'tray::note_trim' shell/src-tauri/src/settings.rs); tray=$(grep -c 'TRIM_ITEM_ID' shell/src-tauri/src/tray.rs); if [ "$lib" -eq 1 ] && [ "$ovl" -eq 1 ] && [ "$st" -ge 1 ] && [ "$snt" -ge 1 ] && [ "$tray" -ge 1 ]; then n=$((n+1)); fi; echo "$n"; test "$n" -eq 4
```

## Output

```text
4
```

Exit status `0`.

## Verdict

PASS — measured `4` against target `4` on 2026-12-23.

## Refinement check (user-visible path)

At target, the run audited the trim-notice path for dead controls or friction:

- All trim entry points still rewrite the one `last_trim` line through
  `tray::note_trim`: the capture worker (`lib.rs:531`), the region overlay
  (`overlay.rs:413`), and the Settings policy-change route (`settings.rs:675`,
  fed by `trim_on_policy_change` → `trim_report`). A trim that takes nothing
  returns `None` from `trim_on_policy_change` and an empty `Trimmed` from an
  insert, so neither route erases the session's last real report:
  `trim_update` returns `None` for an empty report (`tray.rs:307`).
- `last_trim` is installed disabled with `No captures trimmed this session` and
  rewritten in place on the main thread; the item id is its own (`TRIM_ITEM_ID`
  = `last_trim`), never shared with a live control such as `forget_today`.
- Ran the tray and policy-change tests:
  `cargo test --lib tray::tests` → `8 passed; 0 failed`;
  `cargo test --lib capture_store::tests::a_policy_change_trims_the_store_now`
  → `1 passed; 0 failed`.
- PR #220 review response: the wiring leg now also requires
  `trim_on_policy_change` and a `tray::note_trim` call in `settings.rs`, the cargo run legs use `--exact`
  with stderr visible, and the unchanged-cap e2e polls for the post-save
  `capture_store_stats` read (`1 passed`). No dead control or friction found.

## Gate

```text
140 passed, 10 warnings in 29.23s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 366 passed
GATE: PASS
```
