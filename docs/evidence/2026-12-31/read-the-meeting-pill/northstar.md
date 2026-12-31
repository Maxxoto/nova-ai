# Northstar — read-the-meeting-pill

- **PRD:** `docs/prd/read-the-meeting-pill.md`
- **Metric:** Count of the three shipped guarantees that hold: the pill renders the default and a rebound shortcut as Mac glyphs in its control, title and aria-label; a real 29-character Google Meet title fits without clipping at the shell's indicator window width; and the shipping pill evidence image exists
- **Command:** `bash scripts/northstar/read-the-meeting-pill.sh`
- **Target:** 3
- **Measured:** 3 — 2026-12-31

## Output

```text
$ bash scripts/northstar/read-the-meeting-pill.sh
3
$ echo $?
0
```

## Audit at target

Re-read `shell/ui/src/components/meeting/MeetingPill.tsx` and the pill path:
the Stop control is wired to `meeting_indicator_stop` and hides the pill after
the call, the title, `aria-label` and `<kbd>` all render through
`formatMeetingStopKey`, and the indicator window is 420 px so the real
29-character title fits beside the elapsed clock and the Stop control. The
committed evidence image is present and referenced by the PRD. No dead control
or user-visible friction was found.

## Verdict

PASS — measured `3` against target `3` on 2026-12-31.
