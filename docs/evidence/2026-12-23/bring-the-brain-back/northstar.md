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
`origin/stage` at `2026-12-23`.

## Verdict

PASS — measured `9` against target `9` on 2026-12-23.

## User-visible path audit (at target)

Audited the feature's controls on the stage-synced tree, as `LOOP.md`
*Refinement first* asks when the metric is already at target:

- **Resting banner, both phases** (`App.tsx` `panel:resting` listener →
  `ResultPanel` → `PanelBanner`): words, disabled/live `Restart`, and the
  answer staying on screen are covered by `shell/ui/e2e/resting.spec.ts`.
- **Stopped phase revive** (`brain_restart` → `Revive::revive`): the shell
  resets the budget and wakes the supervisor only when stopped; covered by
  `a_restart_after_giving_up_supervises_again`.
- **Refused typed ask + Retry:** a `session_ask` rejection carrying the exact
  `brain offline` refusal leaves the thinking state for the resting banner;
  prose that merely contains the refusal keeps the model banner.
- **Gap found — refused voice/PTT ask was dropped in silence:** `ask.rs`
  only logged a `brain.send` refusal (`eprintln!`) and `lib.rs` discarded the
  result (`let _ = brain.send(...)`). The panel stayed in `transcribing`
  ("Transcribing…") forever, or — if the refusal was emitted as `panel:error`
  — painted the model-error banner. Fixed in this run: both voiced routes now
  emit the exact refusal as `panel:error` (`ask::refused_ask_event`), and
  `App.tsx` routes that exact refusal through the same `leaveOnLinkRefusal`
  branch as the typed ask, ending the turn in the resting banner. Pinned by
  `shell/ui/e2e/resting-ask.spec.ts` (new cases: "a refused voice ask leaves
  transcribing for the resting banner", "a voice failure that only contains the
  refusal keeps the model's banner") and the Rust test
  `ask::tests::a_refused_voice_ask_reports_the_links_own_refusal`.

Test-first proof:

```text
# before the fix, the new e2e case failed:
✘ a refused voice ask leaves transcribing for the resting banner
  Expected: "ask"
  Received: "error"

# after the fix:
Running 6 tests using 5 workers
  6 passed (4.7s)
```

## Gate

```text
142 passed, 10 warnings in 32.63s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 380 passed
GATE: PASS
```

`bash ~/.orca/automations/nova-ai-loop/gate.sh` on this tree, exit 0.
