# Northstar — coach-the-game (2026-12-30 measurement)

- **Requirement:** measure job — the northstar is due a measurement.
- **Metric:** Count of the feature's seven shipped guarantees that hold (R7's HUD
  screenshot is blocked and not counted).
- **Target:** 7

## Command

Run from the repository root:

```bash
bash scripts/northstar/coach-the-game.sh
```

## Output

```text
7
```

Exit status `0`.

## Verdict

PASS — measured `7` against target `7` on 2026-12-30.

## Refinement audit at target

The feature's persisted `Settings::watch` fields — the answer mode (`hud` |
`voice`, R4) and the frame budget (`interval_ms`, R1) — had no control in the
Settings window, so changing either meant hand-editing `settings.json`. The
window now draws a **Coach watch** section with an answer-mode segmented control
and a frame-budget picker, clamped to the shell's 250–30000 ms range and
defaulting to `hud` / 2000 ms when an older profile has no `watch` key. Both
controls persist the full profile through `set_settings` and restore the saved
state on reload.

Proof, test-first (red before the change, green after):

```bash
pnpm --dir shell/ui exec playwright test tests/watch-settings.spec.ts
```

Before: `4 failed` (the Settings window had no watch controls).
After: `4 passed`.

```bash
pnpm --dir shell/ui exec playwright test tests/watch-settings.spec.ts tests/settings-controls.spec.ts
```

```text
29 passed (8.7s)
```

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
175 passed, 10 warnings in 46.07s
ALL CHECKS PASSED
rust: 443 passed
GATE: PASS
```
