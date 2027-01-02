---
feature: pan-a-zoomed-capture
branch: feat/pan-a-zoomed-capture
base: stage
rfc: docs/rfc/RFC-0030-pan-a-zoomed-capture.md
surface: ui
visual: true
order: 290
depends: []
---

# Pan a zoomed capture

- **Owner:** Maxxoto
- **Status:** Proposed — awaiting review
- **Refs:** QA issue #256 (`zoomed capture cannot be panned with trackpad or mouse`) ·
  `shell/ui/src/components/timeline/CaptureViewer.tsx:181-197` (wheel handler steps zoom and
  calls `preventDefault`) · `shell/ui/src/components/timeline/CaptureViewer.tsx:345` (stage
  is `overflow-auto` with no drag/pan handler) · `shell/ui/tests/zoom.spec.ts:141-173`
  (reachability test checks overflow geometry, never pans) · `docs/prd/zoom-a-capture.md` §2
  ("with zoom, pan and the neighbouring captures") · RFC-0030

## 1. Problem

The capture viewer promises zoom **and** pan, but at 4× or 8× a full-screen capture
cannot be panned with a trackpad or mouse. The stage is an `overflow-auto` div
(`CaptureViewer.tsx:345`), while its only wheel listener prevents default and steps
the zoom (`CaptureViewer.tsx:186-196`); the component has no pointer-drag,
`scrollLeft` or `scrollTop` handler at all:

```
$ grep -nE "onWheel|preventDefault|overflow-auto|onPointerDown|onMouseDown|scrollLeft|scrollTop" shell/ui/src/components/timeline/CaptureViewer.tsx
186:    const onWheel = (event: WheelEvent) => {
188:      event.preventDefault();
195:    node.addEventListener("wheel", onWheel, { passive: false });
345:        <div ref={stageRef} data-zoom-stage="true" className="min-h-0 flex-1 overflow-auto bg-muted">
```

QA issue #256 reproduced the cost on the running app at `1687bb80`: at 4× a
3024 × 1964 capture shows only its upper-left corner, a trackpad scroll over the
stage changed the zoom from 4× to 2× instead of moving the frame, and dragging
across the image left the view at the same scroll position. The rest of the capture
is reachable only by dragging the usually hidden macOS overlay scrollbar, so the
user cannot inspect the lower or right part of the frame at 4×/8× — the exact
purpose of zooming in to check a marked region or read text.

The existing reachability test stays green because it asserts `scrollWidth` and
`scrollHeight` are larger than the client size without ever performing a pan
gesture (`shell/ui/tests/zoom.spec.ts:141-173`).

## 2. Solution

While the viewer is above fit and the frame overflows the stage, a primary-button
pointer drag on the stage pans the frame by updating the stage's `scrollLeft` and
`scrollTop` from the pointer movement, with a grab cursor and no text selection or
native image drag; at fit a drag moves nothing. The existing plain wheel and
trackpad pinch keep stepping the zoom without moving the scroll offsets, so the
shipped `zoom-a-capture` R2 gate stays intact. No command, stored byte or setting
changes; RFC-0030 records the pointer-drag mechanism, its alternatives and the
rollback.

| Rejected | Reason |
| --- | --- |
| Make plain wheel scroll/pan instead of zoom | `zoom-a-capture` R2 already gates wheel and pinch as zoom; changing it would break a shipped contract and surprise users |
| Require Space or a modifier with the wheel to pan | A hidden chord users must discover, and it competes with system scroll modifiers |
| Show a styled scrollbar instead of adding drag | macOS overlay scrollbars are hidden by default and still demand a precise pointer target, not a drag gesture |
| Pan with arrow keys | ← and → already walk the day's captures (`zoom-a-capture` R3); reusing them would break that contract |
| Move the image with CSS transforms | Duplicates the stage's existing clamped overflow scroll state and adds a second coordinate system |

## Northstar

- **Metric:** Count of the three shipped guarantees that hold: a pointer drag pans an overflowing zoomed capture in both axes to its far corner, plain wheel still zooms without moving scroll offsets while the frame overflows, and the committed screenshot `docs/evidence/2026-12-24/pan-a-zoomed-capture/ui-zoom-pan.png` exists and is non-empty
- **Command:** `bash scripts/northstar/pan-a-zoomed-capture.sh` → one number on stdout, exit 0 only when the count equals the target
- **Target:** 3
- **Last measured:** 3 — 2026-12-31

## 3. Requirements

- [x] R1 — While the capture viewer is open at a zoom above fit and the frame overflows the
  stage, a primary-button pointer drag on the stage shall pan the frame in both axes in the
  natural direction: dragging right moves the frame right (`scrollLeft` decreases by the
  horizontal drag distance) and dragging down moves the frame down (`scrollTop` decreases by
  the vertical drag distance), so the lower-right corner of a zoomed capture is reachable in
  one drag; a drag at fit shall change neither scroll offset nor zoom, and double-click shall
  still reset to fit.
  - Serves: "at 4× a full-screen capture shows only its upper-left corner and dragging leaves it unmoved."
  - Gate: `cd shell/ui && pnpm exec playwright test tests/zoom.spec.ts -g "drag pans a zoomed capture"` → `1 passed` · evidence: docs/evidence/2026-12-24/pan-a-zoomed-capture/R1.md
- [x] R2 — While the capture viewer is open at a zoom above fit, a plain wheel over the stage
  shall still step the zoom (4× → 2× on a downward notch) and, while the frame still overflows
  after the step, shall leave the stage's `scrollLeft` and `scrollTop` unchanged, preserving the
  shipped `zoom-a-capture` R2 wheel contract while panning is available. A zoom step that still
  overflows anchors the viewport's top-left at the same scroll offsets in the frame; a zoom-out
  step that makes the frame fit clamps both offsets to 0 and re-centers the fitted frame.
  - Serves: "a trackpad scroll over the stage changed 4× to 2× instead of moving the frame" — pan must be added without taking wheel zoom away.
  - Gate: `cd shell/ui && pnpm exec playwright test tests/zoom.spec.ts -g "wheel still zooms without panning"` → `1 passed` · evidence: docs/evidence/2026-12-24/pan-a-zoomed-capture/R2.md
- [x] R3 — The PRD shall show the zoomed capture viewer scrolled to its lower-right region
  after a pointer drag, proving the pan affordance on the real UI.
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-24/pan-a-zoomed-capture/ui-zoom-pan.png` → exit 0 · evidence: docs/evidence/2026-12-24/pan-a-zoomed-capture/R3.md
- [x] R4 — The repository shall carry `scripts/northstar/pan-a-zoomed-capture.sh` that runs
  the two guarantee tests, prints their passing count plus the screenshot check as one
  number, and exits 0 only when the count equals the target.
  - Serves: the northstar number must be reproducible on this Mac after the feature lands.
  - Gate: `bash scripts/northstar/pan-a-zoomed-capture.sh` → `3` · evidence: docs/evidence/2026-12-24/pan-a-zoomed-capture/R4.md

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. Because this is a
`surface: ui` PRD, every requirement also runs `cd shell/ui && pnpm build` alongside that gate.

## 4. Visual

![The capture viewer at 4× scrolled to the lower-right of the stored frame after a pointer drag](docs/evidence/2026-12-24/pan-a-zoomed-capture/ui-zoom-pan.png)

The stored frame opened at 4× and panned to its lower-right corner with a pointer drag, captured
from the shipping UI once R1 lands.

## 5. Out of scope

- Changing plain wheel or pinch from zoom to pan — the shipped wheel contract stays.
- Arrow-key panning — ← and → keep walking the day's captures.
- Kinetic inertia or momentum scrolling.
- Editing, cropping, marking or OCR inside the viewer.
- Changing `capture_original`, the stored bytes, or the 1×–8× zoom range.

## 6. History

- 2026-12-24 — PRD written from QA issue #256's 4× drag and wheel reproduction and the
  current viewer's wheel-only stage handling.
- 2026-12-24 — Review follow-up: clarified the natural drag direction, scoped R2's
  unchanged offsets to frames that still overflow with the fit clamp and re-centering,
  reworded the northstar screenshot check to existence/non-empty to match `test -s`,
  and fixed the baseline `pnpm build` wording.
- 2026-12-24 — R1 landed: the overflowing viewer stage pans on a primary-button pointer drag
  with grab/grabbing cursors, drag at fit is a no-op, and double-click still resets to fit.
- 2026-12-24 — R2 landed: added the Playwright test pinning plain wheel zoom 4× → 2× with
  both scroll offsets unchanged while the frame still overflows, and offsets clamped to 0
  with the fitted frame re-centered; the wheel listener stays unchanged.
- 2026-12-24 — R3 landed: added the `zoom-pan` capture group that seeds the stored frame,
  zooms to 4×, drags the stage to its lower-right corner and commits
  `docs/evidence/2026-12-24/pan-a-zoomed-capture/ui-zoom-pan.png`; `viewerFrame` now reads
  `w_px`/`h_px` so the full 2560 × 1080 frame renders instead of being clipped.
- 2026-12-24 — R4 landed: `scripts/northstar/pan-a-zoomed-capture.sh` runs the two
  Playwright guarantee tests and checks the committed screenshot, printing `3` and
  exiting 0 only at the target.
- 2026-12-24 — Northstar measured at 3/3 via
  `bash scripts/northstar/pan-a-zoomed-capture.sh`; the viewer's zoom/pan path was
  audited for dead controls and friction and none was found.
- 2026-12-24 — Review follow-up on the northstar record: linked feature commit
  `e08e5509`, gave the audit's `shell/ui/tests/zoom.spec.ts` path one spelling, and
  recorded the 8-test / `pnpm build` run at the measured head.
- 2026-12-31 — Northstar re-measured at 3/3 via
  `bash scripts/northstar/pan-a-zoomed-capture.sh` on head `d0c47d33` (the last
  code-bearing commit; the evidence commit that follows is docs-only); the viewer's
  zoom/pan path was audited again (8 Playwright tests and `pnpm build` passed) and no
  dead control or friction was found.
