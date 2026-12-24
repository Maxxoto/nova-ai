# Northstar — read-the-meeting-pill

- **PRD:** `docs/prd/read-the-meeting-pill.md`
- **Metric:** Count of the three shipped guarantees that hold: the pill renders the default and a rebound shortcut as Mac glyphs in its control, title and aria-label; a real 29-character Google Meet title fits without clipping at the shell's indicator window width; and the shipping pill evidence image exists
- **Command:** `bash scripts/northstar/read-the-meeting-pill.sh`
- **Target:** 3
- **Measured:** 3 — 2026-12-24

## Output

```text
$ bash scripts/northstar/read-the-meeting-pill.sh
3
$ echo $?
0
```

## What changed

The Northstar section named `scripts/northstar/read-the-meeting-pill.sh`, but the script
did not exist on the tree, so the command failed with exit 127 and no number could be
produced:

```text
$ bash scripts/northstar/read-the-meeting-pill.sh
bash: scripts/northstar/read-the-meeting-pill.sh: No such file or directory
$ echo $?
127
```

Added the script beside the existing northstar measurements. It executes the two shipped
Playwright guarantees from `shell/ui/tests/meeting-pill.spec.ts` (the Mac-glyph shortcut
in the Stop control's `kbd`, `title` and `aria-label`, and the real 29-character Meet
title fitting at the shell's indicator width) and checks that the committed pill evidence
image exists and is referenced by the PRD.

## Audit at target

Read the shipping pill path (`shell/ui/src/components/meeting/MeetingPill.tsx`): the Stop
control is wired to `meeting_indicator_stop` and hides the pill after the call, the title,
`aria-label` and `<kbd>` all use `formatMeetingStopKey`, and the indicator window is 420 px
so the real title fits. No dead control or user-visible friction was found beyond the
missing measurement command fixed above.

## Verdict

3/3 at target — all three shipped guarantees hold on this tree and the command now exits 0.
