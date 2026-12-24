# Northstar measurement — skip-auxiliary-windows

- **Feature:** `skip-auxiliary-windows` (`docs/prd/skip-auxiliary-windows.md`)
- **Date:** 2026-12-24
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

- `shell/src-tauri/src/capture.rs` — `frontmost_candidate` is the single shared picker
  used by both live context (`live_context.rs:557`) and manual window capture
  (`capture.rs:422`); it requires a non-whitespace title and height ≥ 64 logical points,
  so the untitled strip is skipped and an auxiliary-only list returns no candidate.
- `shell/src-tauri/src/live_context.rs` — the pump and shared buffer use that picker,
  hold the titled content window's frame and name, and admit nothing for an
  auxiliary-only list; tray and panel labels read the held window through `shared_mark`.
- This feature adds no Settings tab, control, button, toggle, field or picker, so there
  is no dead control to fix, and no user-facing friction was found in the picker path.

No production code change was needed at target; only the measurement record and PRD
history were updated.

## Repository gate

```
$ bash ~/.orca/automations/nova-ai-loop/gate.sh
160 passed, 10 warnings in 33.53s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 450 passed
GATE: PASS
```
