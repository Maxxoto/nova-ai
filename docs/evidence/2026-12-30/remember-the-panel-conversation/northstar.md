# Northstar — remember-the-panel-conversation

- **Requirement:** `measure` job — the northstar was due a measurement (last recorded 2026-12-22).
- **Metric:** Count of the feature's eight pinned session guarantees that hold: a finished turn is written with its capture and memory ids, a restarted sidecar restores the thread into the next ask, the episodic window is bounded and keeps turns whole, the window stops at the first omitted turn rather than leaving a hole, an aborted turn is marked and never restored, an abort before the turn starts still leaves its marker, an abort before the turn starts after a finished turn still leaves its marker, and a stale abort flag does not mark the next ask as aborted
- **Target:** 8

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
  tests/unit/test_sidecar_session.py::test_an_abort_before_the_turn_starts_after_a_finished_turn_is_marked \
  tests/unit/test_sidecar_session.py::test_a_stale_abort_flag_does_not_mark_the_next_ask \
  --disable-warnings); st=$?;
n=$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+');
n="${n:-0}"; echo "$n"; test "$st" -eq 0 && test "$n" -eq 8
```

## Output

```text
8
```

Exit status `0` (raw pytest tail: `8 passed, 8 warnings in 0.26s`).

## Verdict

PASS — measured `8` against target `8` on 2026-12-30.

## Refinement check (user-visible path)

At target, the run audited the abort-recording path. `_turn_recorded` was reset only at
the top of `_agent_answer`, which an ask aborted before it starts never reaches. After a
completed turn left the flag `True`, an early abort on the next ask hit
`if self._turn_recorded: return` in `_record_abort`, so the stopped turn left no marker
in `sessions/panel_desktop.json` and a restarted sidecar had no record of it. This is the
same early-abort path R4 requires to leave a marker, just after a prior finished turn.

- Red: `test_an_abort_before_the_turn_starts_after_a_finished_turn_is_marked` failed with
  `the early abort after a finished turn left no marker` — the file held only the first
  turn's `user`/`assistant` records.
- Green: `_run_ask` now resets `_turn_recorded` before its early-abort check;
  `uv run pytest -q tests/unit/test_sidecar_session.py` passed `9 passed, 8 warnings in 0.27s`.
- The new test is now pinned in the Northstar command, so the target and measured
  count are 8 and this path cannot regress while the metric reads full.

## Gate

```text
175 passed, 10 warnings in 31.22s
ALL CHECKS PASSED
rust: 461 passed
GATE: PASS
```
