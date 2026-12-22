# Northstar — make-the-answer-length-count

- **Requirement:** `measure` job — the northstar was due a measurement (last measured
  2026-12-16).
- **Metric:** Count of the feature's six shipped checks that hold: settings keep
  `normal` and reset an unknown stored value to `short`; every ask route — the
  typed `session.ask`, the shared voiced ask used by the voice button and
  push-to-talk — carries the setting through the one helper; a moved switch
  reaches the next ask with no relaunch; the brain asks `normal` for the reasons
  or steps in a short paragraph; `short` is the default and unknown falls back
  to it, with length stated exactly once and no fixed `concise`; and Settings
  ships the wired Answer length control with its committed screenshot
- **Target:** 6

## Command

Run from the repository root:

```bash
bash scripts/northstar/make-the-answer-length-count.sh
```

## Output

```text
6
```

Exit status `0`.

## Refinement check (user-visible path)

Audited the Settings **Answer length** row as a user would:

- `shell/ui/src/components/settings/SettingsWindow.tsx:1545-1558` draws the
  Short/Normal `Segmented` control (`ariaLabel="Answer length"`) with the help
  line `Short answers unless you pick Normal.` and writes the choice through
  `setField({ answer_length: next })`, which persists the full profile with
  `set_settings`.
- `shell/ui/src/components/settings/SettingsWindow.tsx:454` normalises the
  saved value to `short` or `normal` when the window reopens.
- `shell/src-tauri/src/ask.rs:348` and `shell/src-tauri/src/brain.rs:90` call
  `settings::load` then `with_answer_length` at ask time, and
  `src/app/interfaces/sidecar/envelopes.py:105-110` maps every unrecognised
  value to `short`, so the switch takes effect on the next ask without a
  relaunch.

No dead control or user-visible friction was found in this feature's path; no
code change was needed. Re-measured after the audit: `6`, exit status `0`.

## Gate

```text
132 passed, 10 warnings in 22.32s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 356 passed
GATE: PASS
```

## Verdict

PASS — measured `6` against target `6` on 2026-12-20; the Answer length control
and ask routes were audited with no defect found.
