# Northstar — offer-the-meeting-summary-switch

- **Requirement:** measure job — the PRD named a northstar command that was not
  checked in, so the metric had never been measured.
- **Metric:** Count of the three guarantees that hold: Settings → Meetings draws a
  `Meeting context summary` switch from the saved `meeting_context_summary` value
  with an on default, toggling persists through `set_settings` and survives reload
  with a refused write rolled back and explained, and the committed Settings image
  shows the switch in the Meetings section in both themes.
- **Target:** 3

## Command

Run from the repository root:

```bash
bash scripts/northstar/offer-the-meeting-summary-switch.sh
```

## Output

```text
3
```

Exit status `0`.

## Verdict

PASS — measured `3` against target `3` on 2026-12-24. No leg was short, so no
feature change was needed; the missing northstar command was added to run the two
existing Settings tests and check the committed image linked from the PRD.
