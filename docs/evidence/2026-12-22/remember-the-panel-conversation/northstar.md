# Northstar — remember-the-panel-conversation

- **Requirement:** `measure` job — the northstar was due a measurement (last recorded 2026-12-19).
- **Metric:** Count of the feature's seven pinned session guarantees that hold: a finished turn is written with its capture and memory ids, a restarted sidecar restores the thread into the next ask, the episodic window is bounded and keeps turns whole, the window stops at the first omitted turn rather than leaving a hole, an aborted turn is marked and never restored, an abort before the turn starts still leaves its marker, and a stale abort flag does not mark the next ask as aborted
- **Target:** 7

## Command

Run from the repository root:

```bash
out=$(uv run pytest -q \
  tests/unit/test_sidecar_session.py::test_turn_is_written \
  tests/unit/test_sidecar_session.py::test_restart_keeps_the_thread \
  tests/unit/test_sidecar_session.py::test_episodic_window_is_bounded_and_whole \
  tests/unit/test_sidecar_session.py::test_episodic_window_stops_at_the_first_turn_that_does_not_fit \
  tests/unit/test_sidecar_session.py::test_aborted_turn_is_marked_and_never_restored \
  tests/unit/test_sidecar_session.py::test_abort_before_the_turn_starts_is_marked \
  tests/unit/test_sidecar_session.py::test_a_stale_abort_flag_does_not_mark_the_next_ask \
  --disable-warnings); st=$?;
n=$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+');
n="${n:-0}"; echo "$n"; test "$st" -eq 0 && test "$n" -eq 7
```

## Output

```text
7
```

Exit status `0` (raw pytest tail: `7 passed, 8 warnings in 2.81s`).

## Verdict

PASS — measured `7` against target `7` on 2026-12-22.

## Refinement check (user-visible path)

At target, the run audited the episodic window's restored conversation against R3
("keeping the newest whole turns and dropping older ones entire"). `_episodic_block`
counted a turn that did not fit and used `continue`, so it kept scanning older turns: a
tiny old turn could be rendered immediately before the newest turn, as if the two were
adjacent, while the large turn between them was dropped. The dropped-turn marker also
counted only the turns that overflowed the cap rather than every turn that was dropped.

- Red: `test_episodic_window_stops_at_the_first_turn_that_does_not_fit` failed with
  `an older turn was kept past a newer turn that did not fit` and rendered
  `oldest question` + `newest question` with only `1 older turn(s) did not fit`.
- Green: `_episodic_block` now ends the window at the first turn that does not fit and
  counts all dropped turns; `uv run pytest -q tests/unit/test_sidecar_session.py` passed
  `7 passed`.
- The next review round added `test_a_stale_abort_flag_does_not_mark_the_next_ask`
  as a seventh pinned guarantee in the Northstar command, raising the target to 7.

## Gate

```text
136 passed, 10 warnings in 27.53s
ALL CHECKS PASSED
rust: 359 passed
GATE: PASS
```
