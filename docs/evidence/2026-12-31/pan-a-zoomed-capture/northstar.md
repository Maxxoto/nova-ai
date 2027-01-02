# Northstar — pan-a-zoomed-capture

- **PRD:** `docs/prd/pan-a-zoomed-capture.md`
- **Metric:** Count of the three shipped guarantees that hold: a pointer drag pans
  an overflowing zoomed capture in both axes to its far corner, plain wheel still
  zooms without moving scroll offsets while the frame overflows, and the committed
  screenshot `docs/evidence/2026-12-24/pan-a-zoomed-capture/ui-zoom-pan.png` exists
  and is non-empty.
- **Command:** `bash scripts/northstar/pan-a-zoomed-capture.sh`
- **Target:** 3
- **Measured:** 3 — 2026-12-31

## Command and output

```
$ bash scripts/northstar/pan-a-zoomed-capture.sh
3
$ echo $?
0
```

## What the three counted

- `drag pans a zoomed capture` passed in `shell/ui/tests/zoom.spec.ts`: a
  primary-button drag pans the overflowing zoomed stage in both axes to its far
  corner, a drag at fit moves neither offset nor zoom, and double-click resets to
  fit.
- `wheel still zooms without panning` passed in `shell/ui/tests/zoom.spec.ts`: a
  downward wheel notch steps 4× → 2× while the frame overflows and leaves both
  scroll offsets unchanged, then clamps both to 0 and re-centres at fit.
- The PRD's image `docs/evidence/2026-12-24/pan-a-zoomed-capture/ui-zoom-pan.png`
  exists and is non-empty (committed on `stage` in `e08e5509`, Pan a zoomed
  capture #321).

## User-visible path audit

Audited on `feat/pan-a-zoomed-capture` at head `d0c47d33` on 2026-12-31.
`d0c47d33` is the last code-bearing commit on this PR: `38e19073` and the
follow-up clarify touch only `docs/evidence/` and `docs/prd/`, so the measured
code tree is the tree that lands. The
viewer's Zoom out, Zoom in, Fit, Reveal in Finder, Delete, and Close controls are
all wired in `shell/ui/src/components/timeline/CaptureViewer.tsx`: the zoom
buttons call `zoomBy` with clamping and disabled states at 1×/8×, Fit resets
`zoom` to `ZOOM_MIN`, double-click resets to fit, Reveal invokes `capture_reveal`,
Delete opens the typed `ConfirmDelete` guard and invokes `capture_delete`, and
Close calls `onClose`. The stage's pointer drag updates `scrollLeft`/`scrollTop`
under pointer capture, the grab/grabbing cursor appears only while the frame
overflows, `onDragStart` blocks the native image drag, and plain wheel still
steps the zoom without moving the offsets while the frame overflows.

```
$ cd shell/ui && pnpm exec playwright test tests/zoom.spec.ts
  8 passed (4.9s)
$ pnpm build
  ✓ built in 719ms
```

No dead control or new friction was found in this feature's path, so no scope
was added.

## What changed since 2026-12-24

The re-measurement ran after `d0c47d33` merged `stage` into the branch
(`git log --oneline 532213f3..d0c47d33`). The gate counts moved from 162 pytest /
450 Rust to 175 pytest / 443 Rust because that stage sync removed the
write-in-place feature (#362) and added the intervening stage tests, not because
of any change in the viewer.

## Gate

```
$ bash ~/.orca/automations/nova-ai-loop/gate.sh
175 passed, 10 warnings in 35.67s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 443 passed
GATE: PASS
```

- **Gate harness:** `gate.sh` is the local-only harness under
  `~/.orca/automations/nova-ai-loop/`; the repo-tracked check is
  `bash scripts/northstar/pan-a-zoomed-capture.sh` above. The 10 pytest warnings
  are dependency deprecations (Pydantic V2 class-based config and LangGraph
  `Send` import); the `S1: pyyaml missing` line is the local environment probe.
- **Verdict:** PASS — measured `3` against target `3` on 2026-12-31; all three
  guarantees hold and the viewer path has no dead control.
