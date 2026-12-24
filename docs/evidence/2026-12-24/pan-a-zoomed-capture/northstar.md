# Northstar — pan-a-zoomed-capture

- **PRD:** `docs/prd/pan-a-zoomed-capture.md`
- **Metric:** Count of the three shipped guarantees that hold: a pointer drag pans
  an overflowing zoomed capture in both axes to its far corner, plain wheel still
  zooms without moving scroll offsets while the frame overflows, and the committed
  screenshot `docs/evidence/2026-12-24/pan-a-zoomed-capture/ui-zoom-pan.png` exists
  and is non-empty.
- **Command:** `bash scripts/northstar/pan-a-zoomed-capture.sh`
- **Target:** 3
- **Measured:** 3 — 2026-12-24

## Command and output

```
$ bash scripts/northstar/pan-a-zoomed-capture.sh
3
$ echo $?
0
```

## What the three counted

- `drag pans a zoomed capture` passed in `shell/ui/tests/zoom.spec.ts`: a
  primary-button drag pans the overflowing 8× stage in both axes to its far
  corner, a drag at fit moves neither offset nor zoom, and double-click resets to
  fit.
- `wheel still zooms without panning` passed in `shell/ui/tests/zoom.spec.ts`: a
  downward wheel notch steps 4× → 2× while the frame overflows and leaves both
  scroll offsets unchanged, then clamps both to 0 and re-centres at fit.
- The PRD's image `docs/evidence/2026-12-24/pan-a-zoomed-capture/ui-zoom-pan.png`
  exists and is non-empty (committed on `stage` in `e08e5509`, Pan a zoomed
  capture #321).

## User-visible path audit

- The viewer's Zoom out, Zoom in, Fit, Reveal in Finder, Delete, and Close
  controls are all wired (landed in `e08e5509`, inspected in
  `shell/ui/src/components/timeline/CaptureViewer.tsx`): the zoom buttons call
  `zoomBy` with clamping and disabled states at 1×/8×, Fit resets `zoom` to
  `ZOOM_MIN`, Reveal invokes `capture_reveal`, Delete opens the typed
  `ConfirmDelete` guard and invokes `capture_delete`, and Close calls `onClose`.
  The stage's grab/grabbing cursor appears only when the frame overflows,
  `onDragStart` prevents the native image drag, and pointer capture ends the pan
  on pointer up/cancel.

  Verified at head `532213f3` on 2026-12-24:

  ```
  $ cd shell/ui && pnpm exec playwright test tests/zoom.spec.ts
  8 passed (5.0s)
  $ pnpm build
  ✓ built in 706ms
  ```

  So no dead control or friction was found in this feature's path and no scope
  was added.

## Gate

```
$ bash ~/.orca/automations/nova-ai-loop/gate.sh
162 passed, 10 warnings in 32.79s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 450 passed
GATE: PASS
```

- **Verdict:** PASS — measured `3` against target `3` on 2026-12-24; all three
  guarantees hold and the viewer path has no dead control.
