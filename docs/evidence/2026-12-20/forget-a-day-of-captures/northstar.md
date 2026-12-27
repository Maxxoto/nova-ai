# Northstar — forget-a-day-of-captures

- **Requirement:** `measure` job — the northstar was due a measurement (last recorded 2026-12-15).
- **Metric:** Count of the feature's six guarantees that hold: a local day is the half-open range its timestamps fall in, forgetting a local day removes only that day's captures and spares the ones beside it, the count a tray line prints is the same selection the delete removes, forgetting a day marks its memory refs, the tray line names today's count and disables an empty day, and a forget reads back the empty day and says what went
- **Target:** 6

## Command

Run from the repository root:

```bash
out=$(cd shell/src-tauri && cargo test --lib -- --exact capture_store::tests::a_local_day_is_the_range_its_timestamps_fall_in capture_store::tests::forgetting_a_local_day_spares_the_one_beside_it capture_store::tests::counting_a_local_day_sees_the_same_rows_it_forgets capture_store::tests::forgetting_a_day_marks_its_memory_refs tray::tests::the_forget_line_names_the_count tray::tests::a_forget_reads_back_in_words 2>/dev/null); st=$?; n=$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+' | head -n1); n="${n:-0}"; echo "$n"; test "$st" -eq 0 && test "$n" -eq 6
```

## Output

```text
6
```

Exit status `0` (`test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 347 filtered out`).

## Verdict

PASS — measured `6` against target `6` on 2026-12-20.

## Refinement check (user-visible path)

At target, the run audited the tray's forget-today control against R4 ("the title names
today's count"). It refreshed on capture inserts and after its own click, but not after the
other surfaces removed captures: `capture_delete_all` (timeline and Settings "Delete all")
and `capture_delete` (the viewer's delete) left the array offering a stale count — and still
enabled when today was already empty — until the next capture arrived.

- Red: the new test `capture_store::tests::deleting_from_a_window_refreshes_the_forget_line`
  failed to compile before the change (`delete_one_and_refresh` / `delete_all_and_refresh`
  not found, plus the line reader `forget_line_at`), because the two delete commands had no
  line refresh to call.
- Green: `capture_delete_all` and `capture_delete` now go through
  `delete_all_and_refresh` / `delete_one_and_refresh`, which re-read the tray line only
  after a successful delete; a failed delete leaves the line alone.
  `cargo test --lib -- --exact capture_store::tests::deleting_from_a_window_refreshes_the_forget_line`
  → `1 passed`.

## Gate

```text
130 passed, 10 warnings in 22.97s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 351 passed
GATE: PASS
```

Count note: the gate's `rust: 351 passed` is the trailing summary of the lib suite
(`351 passed; 0 failed; 2 ignored`), while the exact-run line above shows
`6 passed; ... 347 filtered out` — `6 + 347 = 353`, the whole suite including the two
`#[ignore]` tests (`models.rs:1107`, `capture.rs:452`) that cargo lists as filtered when a
filter is supplied and as ignored in the unfiltered run.
