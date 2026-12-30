# Northstar — abort-cancels-the-turn

- **Requirement:** `measure` job — the northstar was due a measurement (last recorded 2026-12-22).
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

Exit status `0` (raw pytest tail: `3 passed, 8 warnings in 1.76s`).

## Verdict

PASS — measured `3` against target `3` on 2026-12-30.

## Refinement check (user-visible path)

At target, the run audited the Esc path end to end: the panel's `esc_action` maps an
in-flight ask or research job to `AbortTurn` (pinned by
`esc_aborts_an_in_flight_ask_turn_not_just_read_aloud`), `abort_active_turn` writes
`session.abort` to the sidecar, the sidecar cancels the in-flight turn and answers
`ABORTED`, `supervisor.rs` emits `panel:ask_cancelled`, and `App.tsx` clears the partial
turn and returns to the ready-to-ask state. Research aborts keep their findings via
`panel:aborted`. No dead control or friction was found in the abort path this run.

## Repository gate

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
174 passed, 10 warnings in 124.81s (0:02:04)

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 461 passed
GATE: PASS
```
