# Northstar — remember-the-panel-conversation

- **Requirement:** `measure` job — the northstar was due a measurement (last recorded 2026-12-19).
- **Metric:** Count of the feature's four session guarantees that hold: a finished turn is written with its capture and memory ids, a restarted sidecar restores the thread into the next ask, the episodic window is bounded and keeps turns whole, and an aborted turn is marked and never restored
- **Target:** 4

## Command

Run from the repository root:

```bash
out=$(uv run pytest -q \
  tests/unit/test_sidecar_session.py::test_turn_is_written \
  tests/unit/test_sidecar_session.py::test_restart_keeps_the_thread \
  tests/unit/test_sidecar_session.py::test_episodic_window_is_bounded_and_whole \
  tests/unit/test_sidecar_session.py::test_aborted_turn_is_marked_and_never_restored \
  --disable-warnings); st=$?;
n=$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+');
n="${n:-0}"; echo "$n"; test "$st" -eq 0 && test "$n" -eq 4
```

## Output

```text
4
```

Exit status `0` (raw pytest tail: `4 passed, 8 warnings in 0.23s`).

## Verdict

PASS — measured `4` against target `4` on 2026-12-22.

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

## Gate

```text
135 passed, 10 warnings in 27.22s
ALL CHECKS PASSED
rust: 359 passed
GATE: PASS
```
