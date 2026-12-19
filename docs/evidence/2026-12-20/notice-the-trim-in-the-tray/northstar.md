# Northstar — notice-the-trim-in-the-tray

- **Requirement:** `measure` job — the northstar was due a measurement (last recorded 2026-12-15).
- **Metric:** Count of the feature's four trim-notice guarantees that hold: an insert returns the captures and bytes its trim removed, `trim` still reports the removed ids, the tray renders a trim in words, and both capture routes rewrite the one `last_trim` menu item
- **Target:** 4

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) && cd "$root" && list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" && for t in capture_store::tests::an_insert_reports_what_its_trim_removed capture_store::tests::trim_deletes_the_planned_files_and_reports_the_ids tray::tests::the_last_trim_reads_in_words; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); fi; done; lib=$(grep -c 'tray::note_trim' shell/src-tauri/src/lib.rs); ovl=$(grep -c 'tray::note_trim' shell/src-tauri/src/overlay.rs); tray=$(grep -c 'TRIM_ITEM_ID' shell/src-tauri/src/tray.rs); if [ "$lib" -eq 1 ] && [ "$ovl" -eq 1 ] && [ "$tray" -ge 1 ]; then n=$((n+1)); fi; echo "$n"; test "$n" -eq 4
```

## Output

```text
4
```

Exit status `0`.

## Verdict

PASS — measured `4` against target `4` on 2026-12-20.

## Refinement check (user-visible path)

At target, the run audited the tray path: the disabled `last_trim` record line and both
capture routes that write it (`CaptureWorker` and the region overlay). Both routes called
`note_trim` on every insert, even when the insert returned an empty report, and
`trim_label(empty)` is `No captures trimmed this session`. So the first capture after a
trim that took nothing overwrote the session's last report and falsely claimed nothing had
been trimmed that session.

- Red: `tray::tests::a_capture_that_trims_nothing_keeps_the_last_trim_line` failed before
  the guard:
  `left: Some("No captures trimmed this session")`, `right: None`,
  `test result: FAILED. 0 passed; 1 failed`.
- Green: `note_trim` now routes through `trim_update`, which returns `None` for an empty
  report (leaving the previous line standing) and the report's words otherwise.
  `cd shell/src-tauri && cargo test --lib tray::tests::a_capture_that_trims_nothing_keeps_the_last_trim_line`
  → `test result: ok. 1 passed; 0 failed`.
- The wiring legs still hold: one `tray::note_trim` call in each route and the
  `TRIM_ITEM_ID` item in `tray.rs`; the northstar command above still prints `4`.

## Gate

```text
130 passed, 10 warnings in 22.96s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 351 passed
GATE: PASS
```
