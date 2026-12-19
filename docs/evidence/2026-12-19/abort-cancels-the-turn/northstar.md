# Northstar — abort-cancels-the-turn

- **Requirement:** `measure` job — the northstar was due a measurement (last recorded 2026-12-15).
- **Metric:** abort guarantees holding, out of 3 (no tool step after Esc, settle before the held LLM returns, no aborted turn in history)
- **Target:** 3

## Command

Run from the repository root:

```bash
out=$(uv run pytest -q \
  tests/unit/test_sidecar.py::test_abort_stops_new_tool_steps \
  tests/unit/test_sidecar.py::test_abort_settles_before_the_llm_returns \
  tests/unit/test_sidecar.py::test_aborted_turn_leaves_no_history --tb=no)
n=$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | awk '{print $1}')
echo "${n:-0}"; [ "${n:-0}" -ge 3 ]
```

## Output

```text
3
```

Exit status `0` (raw pytest tail: `3 passed, 8 warnings in 1.35s`).

## Verdict

PASS — measured `3` against target `3` on 2026-12-19.

## Refinement check (user-visible path)

At target, the run audited how the user actually presses Esc. The global Esc tap
(`shell/src-tauri/src/panel.rs`) only cancelled a voice take or aborted a research job; an
in-flight ordinary `session.ask` fell through to stopping read-aloud, even though the panel
footer promises `Esc aborts` and the sidecar guarantees were unreachable from that path.

- Red: `esc_action(false, true, true)` and the ask-active marker did not exist; adding only
  the two unit tests failed to compile with
  `cannot find function esc_action` / `cannot find function turn_is_active`.
- Green: `supervisor.rs` now marks an ask stream active for its whole pump
  (`ActiveAskGuard`), exposes `turn_is_active()` / `abort_active_turn()`, and `panel.rs`
  routes Esc through `esc_action(...)` so a normal ask turn sends `session.abort`.
- Pinned by `panel::tests::esc_aborts_an_in_flight_ask_turn_not_just_read_aloud` and
  `supervisor::tests::an_active_ask_turn_is_visible_to_esc_and_clears_afterwards`.

## Gate

```text
GATE: PASS
```
