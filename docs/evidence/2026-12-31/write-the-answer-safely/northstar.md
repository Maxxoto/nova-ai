# Northstar — write the answer safely

- **PRD:** `docs/prd/write-the-answer-safely.md`
- **Metric:** Count of the retired feature's three guarantees that hold after the
  write path was removed: the configured PTT chord is still consumed before the
  target app, clicking or dragging the panel still never makes Ruoxi key or
  main, and the removed write path stays gone (no `insert.rs`, insert/undo
  commands or panel Insert/Undo callbacks).
- **Command:** `bash scripts/northstar/write-the-answer-safely.sh`
- **Target:** 3 (the two surviving protections hold and the removed write path
  stays gone)
- **Measured:** 2026-12-31

## Command and output

```
$ bash scripts/northstar/write-the-answer-safely.sh
3
$ echo $?
0
```

## What the three counted

- `ptt::tests::chord_keystroke_is_consumed_before_the_target` passed: the active
  event tap still drops the configured chord's key-down, auto-repeat and key-up
  before the target app sees them.
- `panel::tests::panel_style_never_activates_or_steals_focus` passed: the
  `RuoxiPanel` `NSPanel` subclass still overrides `canBecomeKeyWindow` /
  `canBecomeMainWindow` and the panel keeps the non-activating style mask.
- `shell/src-tauri/src/insert.rs` is not tracked and `git grep` finds no
  `insert_answer`, `undo_insertion`, `panel_write_affordance`, `WriteAffordance`
  or `onInsert` in `shell/src-tauri/src` or `shell/ui/src`: the write path the
  owner removed in #362 stays gone.

## Why the northstar changed

`#362` removed the in-place write path at the owner's request and deleted
`scripts/northstar/write-the-answer-safely.sh`, but left the PRD queuing a
measurement for four guarantees (two of which no longer exist) against a
command that no longer existed. Following the retired `daily-brief` precedent,
the PRD is marked retired and the metric counts the two protections that remain
plus the removal staying complete; no surviving guarantee was weakened.

## User-visible path audit

- The removed Insert/Undo controls are gone from `ResultPanel.tsx`; the panel
  now exposes only the compact Copy icon, which calls the shell `copy_answer`
  command and shows a refusal sentence instead of a false "Copied" when the
  write fails. `cd shell/ui && pnpm exec playwright test tests/panel-write.spec.ts`
  passed 5/5, including "the finished answer offers a compact Copy icon and no
  Insert action" and the refused-copy test. No dead control was found in the
  surviving feature path, so no scope was added.

## Verdict

PASS — 3 of 3 post-removal guarantees hold; the retired feature meets its target.
