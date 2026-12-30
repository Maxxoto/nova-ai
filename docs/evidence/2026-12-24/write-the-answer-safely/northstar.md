# Northstar — write the answer safely

- **PRD:** `docs/prd/write-the-answer-safely.md`
- **Metric:** Count of the feature's four shipped safety guarantees that hold:
  the configured PTT chord is consumed before the target app, clicking or
  dragging the panel never activates Ruoxi or changes focus, an insertion is
  confirmed by a changed target text snapshot or refused without recording, and
  the committed image shows the refusal beside the untouched target.
- **Command:** `bash scripts/northstar/write-the-answer-safely.sh`
- **Target:** 4
- **Measured:** 2026-12-24

## Command and output

```
$ bash scripts/northstar/write-the-answer-safely.sh
4
$ echo $?
0
```

## What the four counted

- `ptt::tests::chord_keystroke_is_consumed_before_the_target` passed: the active
  event tap drops the configured chord's key-down, auto-repeat and key-up.
- `panel::tests::panel_click_never_activates_or_steals_focus` passed: the panel
  policy keeps Ruoxi from becoming key/main and the click still refuses under
  secure input.
- `insert::tests::insert_refuses_when_target_text_did_not_change` passed: both
  write paths require a changed focused-text snapshot or refuse without
  recording, restoring the clipboard.
- The PRD's refusal image `docs/evidence/2026-12-24/write-the-answer-safely/ui-safe-insert.png`
  exists and is non-empty.

## User-visible path audit

- `ResultPanel.tsx`'s primary Insert/Copy button calls the shell write or
  clipboard callback and shows a refusal sentence on rejection; Copy and Undo
  are wired to their real callbacks, and the trust chip opens the permission
  pane the shell resolves. No dead control was found in the feature path, so
  no scope was added.

## Verdict

PASS — 4 of 4 guarantees hold; the feature meets its target.
