# Northstar — make-the-answer-length-count

- **Requirement:** northstar job — the built feature had no complete `## Northstar`
  metric.
- **Metric:** Count of the feature's six shipped checks that hold: settings keep
  `normal` and reset an unknown stored value to `short`; every ask route — the typed
  `session.ask`, the shared voiced ask used by the voice button and push-to-talk —
  carries the setting through the one helper; a moved switch reaches the next ask
  with no relaunch; the brain asks `normal` for the reasons or steps in a short
  paragraph; `short` is the default and unknown falls back to it, with length stated
  exactly once and no fixed `concise`; and Settings ships the wired Answer length
  control with its committed screenshot.
- **Target:** 6

## Command

Run from the repository root:

```bash
bash scripts/northstar/make-the-answer-length-count.sh
```

The script executes the Rust tests for settings persistence/normalisation, the
answer-length payload helper and ask-time read, the three sidecar prompt tests, and
checks the three ask routes, the wired Settings control and its visual proof.

## Output

```text
6
```

Exit status `0`.

## Verdict

PASS — measured `6` against target `6` on 2026-12-16.

The repository gate on the same tree:

```text
126 passed, 10 warnings in 25.24s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 346 passed
GATE: PASS
```
