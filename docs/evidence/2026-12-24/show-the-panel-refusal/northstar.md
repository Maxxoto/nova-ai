# Northstar — show-the-panel-refusal

- **Metric:** Count of the four guarantees that hold: a non-empty `panel:error`
  message is painted verbatim in the error banner, an absent or blank payload
  falls back to the generic sentence, a new ask or terminal event clears a stale
  message while abort and link refusals stay out of the error banner, and the
  shipped panel evidence image exists.
- **Command:** `bash scripts/northstar/show-the-panel-refusal.sh`
- **Target:** 4
- **Measured:** 4 — 2026-12-24

The PRD named `scripts/northstar/show-the-panel-refusal.sh` but the script was
not checked in. This run added it: it runs the three
`shell/ui/tests/panel-error-message.spec.ts` gates through Playwright, checks
the PRD-linked `ui-panel-error.png` capture is non-empty, prints the count of
the four guarantees, and exits 0 only at the target.

## Output

```
$ bash scripts/northstar/show-the-panel-refusal.sh
4
$ echo $?
0
```

Repository gate:

```
$ bash ~/.orca/automations/nova-ai-loop/gate.sh
160 passed, 10 warnings in 29.23s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 450 passed
GATE: PASS
```

## Refinement audit

The feature's user-visible path is the panel error banner. Its Retry control is
wired end to end: `PanelBanner` calls `onAction`, which `AnswerStream` receives
as `onRetry`, passed by `App.tsx` as `retryAsk`. `retryAsk` either calls
`brain_restart` when the resting banner shows the stopped phase, or leaves the
error state with `setLiveState("thinking")` (which drops the carried refusal)
and invokes `session_ask` with the capture. The stale-clearing Playwright gate
clicks Retry and asserts the error state and carried message are gone. No dead
control or placeholder was found on this path.

- **Verdict:** PASS — measured `4` against target `4` on 2026-12-24; all four
  guarantees hold and the error-banner path has no dead control.
