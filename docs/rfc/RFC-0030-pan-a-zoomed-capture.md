# RFC-0030 — Pan a zoomed capture with a pointer drag

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-0003](RFC-0003-screen-capture.md) (Screen Capture)
- **Relates to:** [RFC-0003](RFC-0003-screen-capture.md) (the stored frame and the viewer's purpose) · [`docs/prd/zoom-a-capture.md`](../prd/zoom-a-capture.md) (fit, zoom range and reset)
- **Covers (PRD):** [`docs/prd/pan-a-zoomed-capture.md`](../prd/pan-a-zoomed-capture.md)
- **Measured on:** macOS 26.0.1 (25A362), Apple M4 — QA issue #256 evidence on `origin/stage` `1687bb80`, debug build
- **Milestone:** post-M3 — a usability repair to the shipped capture viewer

---

## 1. Summary

The capture viewer already renders the stored frame at 1×–8× and gives it an
`overflow-auto` stage (`shell/ui/src/components/timeline/CaptureViewer.tsx:345`),
but the only wheel handler on that stage calls `event.preventDefault()` and
steps the zoom (`CaptureViewer.tsx:186-196`). There is no pointer-drag,
`scrollLeft`, or `scrollTop` handler anywhere in the component:

```
$ grep -nE "onWheel|overflow-auto|onPointerDown|onMouseDown|scrollLeft|scrollTop" shell/ui/src/components/timeline/CaptureViewer.tsx
186:    const onWheel = (event: WheelEvent) => {
188:      event.preventDefault();
195:    node.addEventListener("wheel", onWheel, { passive: false });
345:        <div ref={stageRef} data-zoom-stage="true" className="min-h-0 flex-1 overflow-auto bg-muted">
```

QA issue #256 reproduced the cost on the running app: at 4× a 3024 × 1964
capture shows only its top-left corner, a trackpad scroll over the stage zooms
4× → 2× instead of moving the frame, and a mouse drag leaves the view unmoved.
The rest of the frame is reachable only through the usually hidden macOS
overlay scrollbar.

**The decision:** while the viewer is above fit, a primary-button pointer drag
on the stage scrolls the stage by the drag distance in both axes, through the
stage's existing `scrollLeft` / `scrollTop` overflow. Plain wheel and trackpad
pinch keep stepping the zoom exactly as R2 of `zoom-a-capture` requires, and
the drag does not alter zoom, reset it, or fire when the frame already fits.

## 2. Motivation

- **A user cannot inspect most of a zoomed capture.** At 4× and 8× a full-screen
  capture is larger than the stage in both axes; without a drag or wheel pan the
  lower and right regions are unreachable through normal trackpad input
  (QA issue #256).
- **The existing reachability test proves only scroll geometry, not input.** The
  Playwright test asserts `scrollWidth > clientWidth` and `scrollHeight >
  clientHeight` (`shell/ui/tests/zoom.spec.ts:141-173`); it never changes
  `scrollLeft` or `scrollTop` with a gesture, so it stayed green while the user
  could not pan.
- **The feature promise says pan.** `docs/prd/zoom-a-capture.md` §2 describes
  opening a capture "in a dialog, with zoom, pan and the neighbouring captures",
  and §4's 4× proof shows only the upper-left region; the pan half never got a
  requirement.
- **The reviewer cannot verify the lower-right pixels.** Checking the marked
  region or reading text at 4×/8× is the purpose of the viewer, and today that
  only works on the top-left quadrant.

## 3. Scope

### In

1. Pointer drag-to-pan on the viewer stage while the rendered frame overflows
   the stage in either axis, updating `scrollLeft` and `scrollTop` by the drag
   delta, with a grab/grabbing cursor and no text selection or native image drag.
2. Preserve the existing wheel/pinch zoom: a plain wheel over the stage still
   steps the zoom and, while the frame still overflows, does not move the scroll
   offsets; a zoom-out that makes the frame fit clamps them to 0 and re-centers it.
3. Playwright coverage for both behaviours, plus one committed capture showing
   the zoomed viewer panned to its lower-right region and a northstar script that
   counts the three shipped guarantees.

### Out

- **Changing wheel/pinch from zoom to pan** — R2 of `zoom-a-capture` gates wheel
  and pinch as zoom; changing it would fail a shipped gate and surprise a user
  who learned the current gesture.
- **Arrow-key panning** — ← and → already walk the day's captures (R3 of
  `zoom-a-capture`); reusing them for pan would break that contract.
- **Kinetic inertia or momentum scrolling** — a direct one-to-one drag already
  reaches every pixel without a physics model, and inertia would make the final
  position depend on timing.
- **Changing `capture_original`, the stored bytes, or the zoom range** — the
  slice is input handling in the existing viewer, not a data or command change.
- **A general image-editing canvas** — cropping, marking or annotating stays
  outside the viewer.

## 4. Detailed Design

### 4.1 What the system does today

Line references re-checked against `origin/stage` at `802ed753`:

- The viewer keeps `zoom` in component state and sizes the `<img>` from the fit
  box (`CaptureViewer.tsx:22-49` constants and `fitWithin`, `:72` zoom state,
  `:257-259` sized frame). The stage is a `overflow-auto` div (`:345`) and the
  image is `draggable={false}` with a double-click handler that resets to fit
  (`:352-364`).
- A native `wheel` listener on the stage (`CaptureViewer.tsx:183-197`) calls
  `preventDefault()` for every non-zero `deltaY`, accumulates the delta, and
  calls `setZoom(stepZoom(...))` at `:193` once the gesture passes
  `WHEEL_STEP_PX` (`50`, declared at `:29`). It never reads or writes
  `scrollLeft` / `scrollTop`.
- No element in `CaptureViewer.tsx` handles `pointerdown`, `pointermove`,
  `pointerup` or `mouse` dragging; `grep -nE "onPointerDown|onMouseDown|scrollLeft|scrollTop"`
  finds nothing.
- The existing Playwright test `zoomed frame keeps its aspect and stays
  reachable` (`shell/ui/tests/zoom.spec.ts:141-173`) sets a narrow viewport,
  zooms to 8×, and checks the image box and overflow geometry, but never pans.
- QA issue #256 attached screenshots before and after a drag at 4× showing the
  same top-left viewer region, and a wheel-down frame showing the zoom dropped
  from 4× to 2×.

### 4.2 The decision

When the stage overflows (`scrollWidth > clientWidth || scrollHeight >
clientHeight`), a primary-button pointer drag on the stage scrolls it in the
natural drag direction (`scrollLeft -= dx`, `scrollTop -= dy`), accumulator-free;
otherwise the pointer does nothing. Wheel behaviour is untouched except that a
zoom-out step to fit clamps the offsets to 0 and re-centers the frame.

| Option | Cost | Why rejected |
| --- | --- | --- |
| Primary-button pointer drag scrolls the stage when it overflows | Small handler in `CaptureViewer.tsx`: pointerdown capture, pointermove scroll, pointerup release, cursor affordance | Chosen: matches the drag expectation reported in QA #256, works with mouse and trackpad, keeps the wheel zoom gate intact |
| Plain wheel pans instead of zooms | Changes the wheel handler and breaks the shipped `zoom steps and resets` gate | `zoom-a-capture` R2 explicitly gates wheel/pinch as zoom; panning must not remove that |
| Space or modifier + wheel pans | Adds a hidden chord the user has to discover and overlaps system scroll modifiers | A drag is visible on the frame (`grab` cursor) and needs no keyboard state |
| Style a visible scrollbar on the stage | Keeps scrolling but not dragging; macOS overlay scrollbar behavior and accessibility vary | QA reports a hidden scrollbar; a styled bar still demands a precise pointer target and does not give drag-pan |
| Pan the `<img>` with CSS transform offsets | Duplicates the stage's existing overflow scroll state and needs clamping against the frame bounds | The stage already owns scroll offsets and clamps them; reuse `scrollLeft` / `scrollTop` instead of a second coordinate system |

### 4.3 Measurement protocol

On this Mac, with the production UI build, the northstar command
`bash scripts/northstar/pan-a-zoomed-capture.sh` runs two Playwright checks in
`shell/ui/tests/zoom.spec.ts` (drag pans a zoomed capture to its far corner;
wheel still zooms without changing scroll offsets) and checks that the committed
image `docs/evidence/2026-12-24/pan-a-zoomed-capture/ui-zoom-pan.png` exists. It
prints the passing count as one number and exits 0 only at the target `3`. Run
it three times with the fix unapplied (inside the implementation PR, after R4's
script and tests exist) and three times after the change; the count must move
from `0` to `3`.

### 4.4 Packaging

No new dependency, crate, binary or artifact. The change ships in the existing
`shell/ui` production build and is covered by the existing Playwright suite.

### 4.5 Rollback

Revert the pointer-drag handlers and cursor class in
`CaptureViewer.tsx`; the stage remains an `overflow-auto` container and wheel
zoom is unchanged, so removing the slice returns the viewer to §4.1 with no
stored data or configuration migration. The new tests and northstar script can
be removed with the same revert.

## 5. Interfaces and data structures

- `data-zoom-stage` — existing stage attribute; the drag handlers attach to the
  stage element selected through `stageRef` and only when it overflows.
- Cursor classes `cursor-grab` / `cursor-grabbing` on the stage while it can pan.
- `scripts/northstar/pan-a-zoomed-capture.sh` — prints the passing count (0–3),
  exit 0 only at `3`.
- No new RPC command, settings key, persistent field or log line.

## 6. Risks and failure modes

| Risk | How it shows up | Mitigation |
| --- | --- | --- |
| Drag starts on a button or scrollbar and clicks the wrong control | A toolbar button or confirm dialog triggers while panning | Attach pointerdown to the stage only, ignore secondary buttons, and release capture on pointerup / pointercancel |
| Drag breaks double-click reset | Two quick drags or a click sequence fails to reset to fit | Keep `onDoubleClick={resetZoom}` on the image; only move the stage when movement occurs |
| Wheel zoom starts panning or loses its step | `zoom steps and resets` fails, or scrolling zooms while dragging | Keep the existing wheel listener unchanged and gate wheel zoom plus unchanged scroll offsets separately |
| Dragging at fit shifts a fitted frame | The 1× frame moves off-center | Only pan when the stage actually overflows; at fit a drag changes no scroll offset |
| Drag selects text or the browser drags the image | A ghost image or text selection follows the pointer | Image already has `draggable={false}`; prevent default on drag start and select-none stays |

## 7. Open questions

None blocking. If a future user request needs trackpad two-finger panning
without a drag, it belongs in a new RFC because plain wheel is already committed
to zoom by `zoom-a-capture` R2.

## 8. Dependencies

| Dependency | Kind | Version or pin | Why |
| --- | --- | --- | --- |
| Existing React viewer | repo code | `shell/ui/src/components/timeline/CaptureViewer.tsx` | The stage and zoom state already exist |
| Existing Playwright suite | repo code | `shell/ui/tests/zoom.spec.ts` | Runs against the production UI build with the existing Tauri stub |
| `zoom-a-capture` R2 | PRD | shipped | Wheel/pinch zoom must keep passing |

The PRD's `depends:` frontmatter lists feature branches that must be carried
before work starts, so it stays `[]`: `zoom-a-capture` is already merged into
`stage`, and its R2 is recorded here as a shipped contract, not a branch to
carry.

## 9. Acceptance mapping

| RFC section | Decision | PRD requirement | Gate |
| --- | --- | --- | --- |
| §4.2 | Pointer drag pans an overflowing stage in both axes | `R1` | `cd shell/ui && pnpm exec playwright test tests/zoom.spec.ts -g "drag pans a zoomed capture"` → `1 passed` |
| §4.2 | Plain wheel still zooms and does not pan | `R2` | `cd shell/ui && pnpm exec playwright test tests/zoom.spec.ts -g "wheel still zooms without panning"` → `1 passed` |
| §4.3 | Committed capture shows the panned viewer | `R3` | `test -s docs/evidence/2026-12-24/pan-a-zoomed-capture/ui-zoom-pan.png` → exit 0 |
| §4.3 | Northstar script counts the three guarantees | `R4` | `bash scripts/northstar/pan-a-zoomed-capture.sh` → `3` |

## 10. Milestone alignment

Post-M3 refinement of the shipped `zoom-a-capture` viewer: it makes the
existing zoom useful for the whole frame before any new capture surface is
added. It is independent of the open shell capture PRs and lands on the UI
surface only.

## 11. Changelog

- 2026-12-24 — RFC written from QA issue #256's 4× drag and wheel evidence and
  the current `CaptureViewer.tsx` wheel handler.
- 2026-12-24 — Review follow-up: scoped the wheel offset guarantee to frames that
  still overflow, defined the zoom-out-to-fit clamp and re-centering, pinned the
  natural drag direction, stated the unapplied-fix baseline run, and recorded
  the re-checked `origin/stage` line references.
