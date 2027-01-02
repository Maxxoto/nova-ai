# Northstar — offer-the-meeting-summary-switch

- **Requirement:** measure job (northstar refresh; last measured 2026-12-24).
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

## Audit

Even at target, the Settings path was audited as a user would use it. The
`Meeting context summary` switch persists, reloads and rolls back a refused write
as designed. The audit found one remaining Settings control with the same
swallowed-refusal friction: the Privacy → **Offline mode** switch still used the
optimistic `setField` write, so a rejected `set_settings` left the switch and the
"Offline mode is on" banner claiming network calls were blocked while the shell
kept its old value and showed no reason.

Fixed test-first: added
`shell/ui/tests/settings-controls.spec.ts` → "a rejected Offline mode write puts
the switch back and shows the reason" (red before the change: the switch stayed
`aria-checked="false"` after a refused write), then gave `commitOffline` the same
persisted-value rollback and refusal alert the other confirmed Settings switches
use. The test passes and the full gate prints `GATE: PASS`.

## Verdict

PASS — measured `3` against target `3` on 2026-12-31; one test-first usability
fix landed for the audited Settings refusal path.
