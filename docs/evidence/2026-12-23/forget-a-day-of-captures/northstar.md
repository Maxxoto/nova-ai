# Northstar — forget-a-day-of-captures

- **Requirement:** `measure` job — the northstar was due a measurement (last recorded 2026-12-20).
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

Exit status `0` (`test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 363 filtered out`).

## Verdict

PASS — measured `6` against target `6` on 2026-12-23.

## Refinement check (user-visible path)

At target, the run audited the tray's forget-today control against R4 ("the title names
today's count"). The line refreshed on capture inserts, on deletes from other surfaces and
after its own click, but never on the clock: an always-running tray kept yesterday's count
and enabled state across local midnight, so the title promised captures from a day a click
would not touch.

- Red: the new test `tray::tests::the_forget_line_refreshes_when_the_local_day_rolls_over`
  failed to compile before the change (`ms_until_next_local_day` not found), because there
  was no boundary calculation or day-rollover refresher.
- Green: `ms_until_next_local_day` computes the wait to the machine's next local midnight in
  any offset (never zero, so the loop cannot spin), and `spawn_day_rollover_refresh` (wired
  in the Tauri setup after `tray::install`) sleeps to that boundary, refreshes the line, and
  repeats for the life of the process.
  `cargo test --lib -- --exact tray::tests::the_forget_line_refreshes_when_the_local_day_rolls_over`
  → `1 passed`.

## Gate

```text
140 passed, 10 warnings in 28.76s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 367 passed
GATE: PASS
```

Count note: the gate's `rust: 367 passed` is the trailing summary of the lib suite
(`367 passed; 0 failed; 2 ignored`), while the exact-run line above shows
`6 passed; ... 363 filtered out` — `6 + 363 = 369`, the whole suite including the two
`#[ignore]` tests (`models.rs:1107`, `capture.rs:452`) that cargo lists as filtered when a
filter is supplied and as ignored in the unfiltered run.
