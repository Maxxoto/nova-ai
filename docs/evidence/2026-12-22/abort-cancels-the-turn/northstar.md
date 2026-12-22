# Northstar — abort-cancels-the-turn

- **Requirement:** `measure` job — the northstar was due a measurement (last recorded 2026-12-19).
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

Exit status `0` (raw pytest tail: `3 passed, 8 warnings in 1.59s`).

## Verdict

PASS — measured `3` against target `3` on 2026-12-22.

## Refinement check (user-visible path)

At target, the run audited what the panel shows after the user presses Esc during an
ordinary ask. The sidecar correctly settled with `ABORTED`, but the supervisor's
`AskSignal::Aborted` arm emitted `panel:error`, so `App.tsx` painted the red model-error
banner — "Couldn’t reach the model. Your capture is safe locally." — with a Retry button.
A deliberate stop was reported as a provider failure.

- Red: `shell/ui/e2e/resting-ask.spec.ts::an aborted ask returns the panel to ready, not
  the model-error banner` expected `data-phase="ask"` and got `data-phase="error"`;
  the new Rust test failed to compile because `aborted_ask_event` did not exist.
- Green: `supervisor.rs` emits `panel:ask_cancelled` for an aborted ask, and `App.tsx`
  clears the partial answer and returns the panel to its ready-to-ask state on that event
  (and on a legacy `panel:error` whose message is `aborted by user`).
- Proof: `cargo test --lib an_aborted_ask_sends_the_panel_back_not_the_error_banner` →
  `1 passed`; `pnpm --dir shell/ui exec playwright test e2e/resting-ask.spec.ts` → `4 passed`.

## Gate

```text
GATE: PASS
```
