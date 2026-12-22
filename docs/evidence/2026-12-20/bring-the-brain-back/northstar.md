# Northstar — bring-the-brain-back

- **Requirement:** northstar `measure` job — re-measure the built feature's metric.
- **Metric:** Count of the feature's nine shipped recovery guarantees whose proof holds on
  this tree: the supervisor announces the link leaving and returning, the wire event names
  and payloads match what the panel listens for, a restart after giving up supervises
  again with a fresh budget, the resting banner shows both phases in their own words
  above the answer with the coming-back action disabled and the stopped action live, the
  spent-budget banner's Restart asks the shell for a restart, a refused ask ends in the
  resting banner with Retry requesting a restart and no queued ask, a Retry while a
  restart is scheduled sends nothing, an error that merely contains the refusal keeps the
  model's banner, and the shipped screenshot of the resting states exists. The three
  supervisor legs run their Rust tests; the five UI legs require `shell/ui` to type-check,
  pin the assertions inside each named test block of the shipping e2e specs, and pin the
  implementation wiring tokens in `App.tsx`, `ResultPanel.tsx`, `AnswerStream.tsx` and
  `PanelBanner.tsx` on non-comment source lines — they check that the specs still carry the
  assertions and the UI still wires them, not that a browser ran them — and the screenshot
  leg checks the committed image exists.
- **Target:** 9

## Command

Run from the repository root:

```bash
bash scripts/northstar/bring-the-brain-back.sh
```

## Output

```text
9
```

Exit status `0`, re-run on the `feat/bring-the-brain-back` tree synced with
`origin/stage` at `2026-12-20`, and re-measured after the #205 review follow-up.

## Verdict

PASS — measured `9` against target `9` on 2026-12-20.

## User-visible path audit (at target)

Audited the feature's controls on the stage-synced tree, as `LOOP.md`
*Refinement first* asks when the metric is already at target:

- **Resting banner, coming-back phase** (`App.tsx` `panel:resting` listener →
  `ResultPanel` → `PanelBanner`): renders both-phase words above the answer;
  `Restart` is disabled while a restart is already scheduled, and Retry sends
  nothing in that phase. Covered by `shell/ui/e2e/resting.spec.ts` and
  `resting-ask.spec.ts`.
- **Resting banner, stopped phase:** `Restart` is enabled and invokes
  `brain_restart`; the shell's `Revive` resets the budget and wakes the
  supervisor only when stopped. Covered by the same specs and the Rust
  `a_restart_after_giving_up_supervises_again` test.
- **Spent-budget `degraded` state:** `AnswerStream` paints the stopped-phase
  banner with `onRestartBrain` wired to `brain_restart`, so the action does not
  render live while unhandled.
- **Refused ask + Retry:** a `brain offline` refusal ends in the resting banner
  and Retry requests `brain_restart` instead of queueing `session_ask`; prose
  errors that merely contain the refusal keep the model's error banner.

No dead control or user-visible friction found. The wiring claims above are
checked by the northstar script's UI legs against the four UI source files, so
a regression in `App.tsx`, `ResultPanel.tsx`, `AnswerStream.tsx` or
`PanelBanner.tsx` lowers the metric instead of leaving it green on spec text
alone.

## Gate

```text
132 passed, 10 warnings in 22.24s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 356 passed
GATE: PASS
```

`bash ~/.orca/automations/nova-ai-loop/gate.sh` on this tree, exit 0.
