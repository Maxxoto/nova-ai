# Northstar — zoom-a-capture

- **Requirement:** measure job — the northstar was due a measurement (last measured
  2026-12-16).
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

At target the viewer was audited for user-visible friction and one real defect was found:
the zoomed `<img>` inherited Tailwind preflight's `img { max-width: 100% }`. Its inline
`width` and `height` both grow with zoom, but `max-width` clamped only the width to the
stage, so a 64 × 64 stored frame at 8× rendered 322 × 512 instead of 512 × 512 — a distorted
image on the surface whose point is seeing what was captured.

- `shell/ui/src/components/timeline/CaptureViewer.tsx`: the frame now carries `max-w-none`
  so zoom is uniform and the overflow stays scrollable.
- `shell/ui/tests/zoom.spec.ts`: `zoomed frame keeps its aspect and stays reachable` pins
  the 512 × 512 box in a narrow viewport and that both edges scroll. Red without the fix
  (`Expected: 512 / Received: 322`), green with it.

Re-measured after the fix:

```text
6
```

Exit status `0`.

## Gate

```text
132 passed, 10 warnings in 22.08s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 356 passed
GATE: PASS
```

`pnpm --dir shell/ui build` → exit 0. `pnpm --dir shell/ui exec playwright test tests/zoom.spec.ts` → `5 passed`.

## Verdict

PASS — measured `6` against target `6` on 2026-12-20.
