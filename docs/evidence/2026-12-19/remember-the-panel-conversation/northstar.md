# Northstar — remember-the-panel-conversation

- **Requirement:** `measure` job — the northstar was due a measurement (last recorded 2026-12-15).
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

Exit status `0` (raw pytest tail: `4 passed, 8 warnings in 0.20s`).

## Verdict

PASS — measured `4` against target `4` on 2026-12-19.

## Refinement check (user-visible path)

At target, the run audited the abort paths against R4 ("when a turn is aborted, the session
shall record an abort marker"). Esc can land before the ask task enters the agent loop; the
early return in `_run_ask` answered the shell with `aborted by user` but wrote no session
record, so a restarted process had no marker for a turn the user stopped.

- Red: `test_abort_before_the_turn_starts_is_marked` failed with
  `an ask aborted before it started left no session record at all`.
- Green: `_run_ask` now calls `_record_abort(params)` on the pre-start abort path, so the
  question and its captures are kept with the abort marker and no answer text; the new test
  and the five existing session tests pass (`6 passed`).

## Gate

```text
130 passed, 10 warnings in 22.04s
ALL CHECKS PASSED
rust: 349 passed
GATE: PASS
```
