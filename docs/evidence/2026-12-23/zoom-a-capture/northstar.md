# Northstar — zoom-a-capture

- **Requirement:** measure job — the northstar was due a measurement (last measured
  2026-12-20).
- **Metric:** Count of the feature's six shipped checks that hold: five behavioural guarantees
  — the stored frame is served byte for byte and a path outside the store is refused, the
  viewer opens at fit and steps 1×–8× with a double-click reset, ← and → walk the captures of
  the same day and Esc closes over an unmoved Timeline, the row's metadata is shown with
  Reveal in Finder wired to the confined file, delete goes through the shared typed-DELETE
  guard and closes the viewer — plus the committed visual proof referenced by this PRD.
- **Target:** 6

## Command

Run from the repository root:

```bash
bash scripts/northstar/zoom-a-capture.sh
```

## Output

```text
6
```

Exit status `0`.

## Refinement at target

At target the viewer was audited for user-visible friction and one real keyboard defect was
found: the viewer is a modal (`role="dialog" aria-modal="true"`) but opening it left keyboard
focus on the Timeline card behind the overlay, and Tab moved through the Timeline's own
controls instead of the viewer's. A keyboard user could not reach Zoom, Fit, Reveal, Delete
or Close without tabbing through the surface behind the modal.

- `shell/ui/src/components/timeline/CaptureViewer.tsx`: the dialog takes focus on open,
  Tab and Shift+Tab cycle only through its enabled controls, and closing restores focus to
  the card that opened it (when that card still exists).
- `shell/ui/tests/zoom.spec.ts`: `the viewer keeps keyboard focus inside the dialog` opens
  the viewer, proves focus moved into the dialog, tabs and shift-tabs eight times each
  staying inside it, and proves Esc returns focus to the opening card. Red before the fix
  (`expect.poll(insideViewer).toBe(true)` timed out); green after it.

Re-measured after the fix:

```text
6
```

Exit status `0`.

## Gate

```text
142 passed, 10 warnings in 29.92s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 379 passed
GATE: PASS
```

`pnpm --dir shell/ui build` → exit 0. `pnpm --dir shell/ui exec playwright test
tests/zoom.spec.ts` → `6 passed`.

## Verdict

PASS — measured `6` against target `6` on 2026-12-23.
