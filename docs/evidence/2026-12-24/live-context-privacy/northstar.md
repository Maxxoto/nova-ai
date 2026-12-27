# Northstar — live-context-privacy

- **Date:** 2026-12-24
- **Metric:** Count of the feature's three shipped guarantees that hold: OS
  chrome and overlay windows are never eligible live-context candidates, an
  off-list change purges matching held frames immediately, and an ask snapshot
  never attaches frames from an off-listed app.
- **Target:** 3
- **Measured:** 3

## Command

```bash
bash scripts/northstar/live-context-privacy.sh
```

## Output

```text
3
```

Exit code: 0 (all three guarantees hold: the layer-0 candidate picker excludes
OS chrome/overlays, `retune` purges newly off-listed held frames, and
`ask_snapshot` filters off-listed apps out under the same lock while keeping
the pause, off, low-power and display-sleep doors).

The PRD named `scripts/northstar/live-context-privacy.sh` before it was checked
in, so this run added the command that runs the three deterministic cargo tests
from RFC-0022 §4.3 and counts their passes.

## User-visible path audit

Settings → Live context has three controls: the Live context switch, the Window
picker and Never watch these apps with Save apps. `pnpm exec playwright test
tests/settings-controls.spec.ts --grep "Live context settings"` passes (1
passed): the switch toggles and persists through `set_settings`, the window
picker saves 120 s, the off-list saves normalized app names, and all three
restore when Settings reopens. The shell retunes the buffer from saved settings
on every pump turn and the ask path filters against the current off-list, so
the controls act end to end. No dead control or friction was found to fix in
this measurement.
