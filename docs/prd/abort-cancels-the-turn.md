---
feature: abort-cancels-the-turn
branch: feat/abort-cancels-the-turn
base: stage
rfc: docs/rfc/RFC-0007-agent-brain.md
surface: sidecar
order: 35
depends: []
---

# Make Esc stop the turn it says it stopped

- **Owner:** Maxxoto
- **Status:** Implemented (2026-12-08) — 3/3 requirements ticked, merged in [#18](https://github.com/Maxxoto/nova-ai/pull/18); evidence in [`docs/evidence/2026-12-08/abort-cancels-the-turn/`](../evidence/2026-12-08/abort-cancels-the-turn/)
- **Refs:** `src/app/interfaces/sidecar/server.py:687-690` (abort sets a flag and answers
  `{"aborting": true}`), `:725-733` (`_run_ask` checks that flag once), `:94`
  (`self._abort`), `src/app/application/services/tool_loop.py:40-48` (`run_tool_loop` takes
  no abort token) · RFC-0007 *Abort* (lines 55-59) · RFC-0002 AC-06, line 143 (Esc →
  `session.abort`)

## 1. Problem

RFC-0007 promises three things about Esc: the cancellation token is checked "(a) before each
LLM call, (b) between tool executions, and (c) forwarded into the in-flight LiteLLM request's
cancellation support", and "no new steps start".

The code does none of the three. `session.abort` only sets an event and replies `aborting`:

```python
elif method == "session.abort":
    self._abort.set()                                    # server.py:688
    await self._send(RpcResponse(id=request.id, result={"aborting": True}))
```

`_run_ask` tests that event **once**, before calling `_agent_answer` (`:726`), and
`run_tool_loop` has no abort parameter at all — so nothing between LLM calls or between tool
executions looks at it.

Measured against the live tree, with a stub client that takes 1s per call (like a real
endpoint) and Esc pressed during the first call:

```
module in use: .../src/app/interfaces/sidecar/server.py
  t= 0.32s  llm call 1 starts
  t= 0.32s  session.abort (Esc)
  t= 1.32s  llm call 1 returns
  t= 1.32s  upstream memory.search runs        <- a tool step started after Esc
  t= 1.38s  llm call 2 starts                  <- a new LLM call after Esc
  t= 2.38s  llm call 2 returns
  t= 2.38s  ask settled

abort returned to idle after : 2.06s
work started after the abort: 5 item(s)
turns kept in history        : 1
```

Three costs, all user-visible:

1. **Esc does not stop the turn.** 2.06s of paid model time and one tool round-trip ran after
   the user pressed stop; on a stalled provider that tail is the whole provider timeout.
2. **Tool effects the user cancelled still happen.** A `memory_search` the user aborted
   executed anyway, and a tool that writes would have written.
3. **The aborted answer enters history.** `turns kept in history: 1` — the rejected answer is
   now in the episodic window (`_turns`) and shapes the next answer, so the user's "stop"
   became "say that again but quieter".

The panel is the half that is honest: the stream stops, the request returns `ABORTED`, the
panel goes idle. Everything behind it kept running.

## 2. Solution

Give the loop the same cancellation the server already has: `run_tool_loop` takes an abort
check and returns early — before each LLM call and between tool executions — and
`session.abort` cancels the ask task so asyncio cancellation propagates into the in-flight
HTTP request. `_run_ask` answers the JSON-RPC id with the `ABORTED` error from a `finally`
path (so cancellation cannot leave a request unanswered, or the shell hangs on it), and an
aborted turn appends nothing to the session history.

| Rejected | Reason |
| --- | --- |
| Keep the flag as the only signal (today's shape) | The only checks are outside the loop, so a 30s provider stall holds Esc for 30s and a tool step still runs |
| Cancel the task without a `finally` reply | The shell waits on a request id that never returns; a hang is worse than a slow stop |
| Kill and respawn the sidecar | Throws away the session, the warm memory digest and the pending upstream futures to do what a cancellation already does |
| Skip only the history write (R3 alone) | Stops the stale context but still pays for the two LLM calls and the tool step the user cancelled |
| Let the loop finish and reconcile afterwards | "No new steps start" is the contract; a compensating pass cannot un-burn tokens or undo a tool effect |

## Northstar

- **Metric:** abort guarantees holding, out of 3 (no tool step after Esc, settle before the held LLM returns, no aborted turn in history)
- **Command:** `out=$(uv run pytest -q tests/unit/test_sidecar.py::test_abort_stops_new_tool_steps tests/unit/test_sidecar.py::test_abort_settles_before_the_llm_returns tests/unit/test_sidecar.py::test_aborted_turn_leaves_no_history --tb=no); n=$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | awk '{print $1}'); echo "${n:-0}"; [ "${n:-0}" -ge 3 ]` → one number on stdout, exit 0 only when all three pass
- **Target:** 3
- **Last measured:** 3 — 2026-12-30

## 3. Requirements

- [x] R1 — When `session.abort` arrives while a turn is running, no new tool step shall start
  for that turn.
  - Serves: tool effects the user cancelled still executing.
  - Gate: `uv run pytest -q tests/unit/test_sidecar.py -k abort_stops_new_tool_steps` → `1 passed`
  - evidence: docs/evidence/2026-12-08/abort-cancels-the-turn/R1.md
- [x] R2 — When `session.abort` arrives during an in-flight LLM call, the ask shall settle
  with the `ABORTED` error without waiting for that call to return.
  - Serves: Esc holding the turn open for the rest of the provider call.
  - Gate: `uv run pytest -q tests/unit/test_sidecar.py -k abort_settles_before_the_llm_returns` → `1 passed`
  - evidence: docs/evidence/2026-12-08/abort-cancels-the-turn/R2.md
- [x] R3 — When a turn is aborted, its answer shall not be appended to the session history.
  - Serves: the rejected answer becoming context for the next answer.
  - Gate: `uv run pytest -q tests/unit/test_sidecar.py -k aborted_turn_leaves_no_history` → `1 passed`
  - evidence: docs/evidence/2026-12-08/abort-cancels-the-turn/R3.md

### Baseline gate

Every requirement also satisfies the repository gate: `bash ~/.orca/automations/nova-ai-loop/gate.sh`
prints `GATE: PASS`.

## 4. Out of scope

- Streaming-backed answers (`streaming=True`) and per-token abort latency; this PRD is the
  non-streaming tool loop the sidecar runs today.
- Reverting effects of tools that already completed before the abort — RFC-0007 says they
  stand, and this PRD keeps that.
- The `agent.tool_step` progress counter's `step`/`of` semantics.
- TTS stop and panel dismissal in the shell (RFC-0002 AC-06); the sidecar's half only.

## 5. History

- 2026-12-08 — PRD written from the measurement above (Esc during the first LLM call: 2.06s
  tail, one tool step, one extra LLM call, one aborted turn kept in history).
- 2026-12-08 — R1 done: `run_tool_loop` takes a `should_stop` check and the sidecar passes
  `self._abort.is_set`, so an abort mid-turn starts no further tool step.
- 2026-12-08 — R2 done: `session.abort` cancels the in-flight ask task, so cancellation
  reaches the held LLM call, and `_run_ask` answers the request id with `ABORTED` from its
  cancellation path.
- 2026-12-08 — R3 done: the history append checks `_abort` at the append itself, so an answer
  that streamed before Esc reached the task is not kept, and the next ask's episodic block
  carries only turns the user kept.
- 2026-12-08 — status set to `Implemented`: the record now says what merged, not what was ready to merge.
- 2026-12-15 — northstar added: all 3 abort guarantees hold, measured 3 against target 3.
- 2026-12-15 — northstar command tightened after review: exact test node IDs instead of `-k` substrings, and the command exits non-zero unless all three pass.
- 2026-12-19 — northstar re-measured 3 against target 3; refinement fixed the shell Esc tap
  so an in-flight ordinary ask is aborted via `session.abort` instead of falling through to
  stopping read-aloud (the footer's "Esc aborts" was dead for non-research asks).
- 2026-12-22 — northstar re-measured 3 against target 3; refinement fixed the panel's
  abort path emitting `panel:error`, so Esc now returns to the ready-to-ask state instead
  of painting "Couldn't reach the model" with a Retry button (evidence:
  `docs/evidence/2026-12-22/abort-cancels-the-turn/northstar.md`).
- 2026-12-30 — northstar re-measured 3 against target 3; audit of the Esc/abort path
  found no dead control or friction (evidence:
  `docs/evidence/2026-12-30/abort-cancels-the-turn/northstar.md`).
