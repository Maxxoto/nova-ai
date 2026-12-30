# Northstar measurement — skip-auxiliary-windows

- **Feature:** `skip-auxiliary-windows` (`docs/prd/skip-auxiliary-windows.md`)
- **Date:** 2026-12-31
- **Branch:** `feat/skip-auxiliary-windows`
- **Target:** 3

## Measurement

Command: `bash scripts/northstar/skip-auxiliary-windows.sh`

```
$ bash scripts/northstar/skip-auxiliary-windows.sh
3
$ echo $?
0
```

Verdict: **3 of 3** — the metric meets the target.

## User-visible path audit (refinement rule)

At target, audited the feature's user-visible path:

- `shell/src-tauri/src/capture.rs` — `eligible_window` / `frontmost_candidate` still require a
  non-whitespace title and height ≥ 64 logical points alongside the layer-0, own-process and
  system-app checks, and both live context (`live_context.rs`) and manual window capture use
  that single picker.
- `shell/src-tauri/src/live_context.rs` — `pump_once` and `pump_shared_turn` pick through
  `front_window` → `frontmost_candidate`, hold the titled content window's frame, and admit
  nothing when only auxiliary windows are listed.
- `shell/ui/src/components/settings/SettingsWindow.tsx` — the Live context enabled toggle,
  window-length select and "Never watch these apps" input plus "Save apps" button all call
  `setField` / `commitOffList`, commit through the settings save path and restore from the
  saved settings record; covered by `shell/ui/tests/settings-controls.spec.ts`.

No dead control, broken persistence or user-facing friction was found in the picker, pump or
Settings live-context path. No production code change was needed at target; only the
measurement record and PRD history were updated.

## Repository gate

```
$ bash ~/.orca/automations/nova-ai-loop/gate.sh
175 passed, 10 warnings in 33.79s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 443 passed
GATE: PASS
```
