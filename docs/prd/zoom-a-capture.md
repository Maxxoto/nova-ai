---
feature: zoom-a-capture
branch: feat/zoom-a-capture
base: stage
rfc: docs/rfc/RFC-0003-screen-capture.md
surface: ui
visual: true
order: 160
depends: []
---

# Zoom a capture

- **Owner:** Maxxoto
- **Status:** Complete — R1 merged in [#72](https://github.com/Maxxoto/nova-ai/pull/72) (2026-12-10); R2–R6 landed on `feat/zoom-a-capture`
- **Refs:** `shell/ui/src/components/timeline/TimelineView.tsx:317` (`thumbTargets` —
  the newest 12 cards get a **480 px thumbnail**, and that is the largest image
  the window ever shows) · `:306-313` (a row is a card, not a control: the only
  click target is Delete) · `shell/src-tauri/src/timeline.rs:25`
  (`MAX_THUMB_PX = 1024` — the ceiling `capture_thumbnail` clamps to) ·
  `:119-121` (`clamp_thumb_px`) · `:40-54` (`TimelineRow`: `w_px`, `h_px`,
  `scale`, `bytes`, `pinned`, `inserted_app`) · `overlay.rs:121-126`
  (`region_marked_png`: the **stored** region capture is the whole display frame
  with the selection marked, not the crop) · `docs/prd/full-screen-capture-with-selected-area-marked.md`
  R3 (the *thumbnail* crops to the selection, on purpose)

## 1. Problem

A capture is stored at full display size and the app can only show it at 480 px
in a card. There is no way to look at what was actually captured.

The numbers are not close. The store on this machine holds one region capture:
`2560 × 1080`, 555 KB, with the selection marked at `(943, 108, 1034, 672)`. The
Timeline draws that as a 480 px thumbnail — a **5.3× downscale** — and nothing in
the window opens it larger:

```tsx
// TimelineView.tsx:317
const thumbTargets = useMemo(() => filtered.slice(0, THUMB_LIMIT).map((row) => row.capture_id), [filtered]);
```

The commands that exist cap the edge at 1024 px on purpose
(`timeline.rs:25`, `clamp_thumb_px`), so even the biggest image the shell will
render is a thumbnail. A user who wants to check the marked region, read the text
in a screenshot, or confirm what the model was shown has no surface for it.

Cost: a full-screen capture that cannot be looked at is a capture the user
cannot verify — and verification is the whole reason the frame is stored whole.

## 2. Solution

A capture viewer: click a card and the stored frame opens at full resolution in
a dialog, with zoom, pan and the neighbouring captures of the same day one
keystroke away. The viewer shows the **stored bytes**, not a re-render: the mark
is already in the pixels, and the point of the surface is to see what the model
saw.

Serving it needs one new read path. `capture_thumbnail` exists so the Timeline
can draw 12 cheap images; it deliberately clamps to 1024 px. The viewer asks a
new command for the stored file unchanged, which is the same bytes on disk that
`capture_image.for_model` hands the sidecar.

| Rejected | Reason |
| --- | --- |
| Raise `MAX_THUMB_PX` and reuse the thumbnail command | That command decodes, crops to the selection and re-encodes — the viewer would show a transcoded, cropped image and call it the capture. The stored file is the artefact. |
| Open the file in Preview | Leaves the app, loses the metadata the row already has, and macOS opens a second app over the panel — the switch the product exists to remove. |
| Render the selection yourself on top of the image | The mark is baked into the stored pixels (`region_marked_png`). Drawing it again would show two rectangles that can disagree. |
| Scroll-to-zoom a full-size image inside the card | A 2560 px image inside a 480 px card is a thumbnail with a scrollbar; the card keeps the crop-and-draw the timeline needs. |

## Northstar

- **Metric:** Count of the feature's six shipped guarantees that hold: the stored frame is
  served byte for byte and a path outside the store is refused, the viewer opens at fit and
  steps 1×–8× with a double-click reset, ← and → walk the captures of the same day and Esc
  closes over an unmoved Timeline, the row's metadata is shown with Reveal in Finder wired to
  the confined file, delete goes through the shared typed-DELETE guard and closes the viewer,
  and the shipped screenshot exists
- **Command:** `(n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'zoom-a-capture northstar: cargo test --list failed, so no rust leg ran\n' >&2; t(){ printf '%s\n' "$list" | grep -qx "$1: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$1" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; }; if t timeline::tests::capture_original_serves_the_stored_bytes_and_refuses_escape; then n=$((n+1)); else printf 'zoom-a-capture northstar leg failed: stored bytes served and escape refused\n' >&2; fi; if grep -qF 'invokeTauriAsync("capture_original", { captureId: row.capture_id })' shell/ui/src/components/timeline/CaptureViewer.tsx && grep -qF 'export const ZOOM_MIN = 1;' shell/ui/src/components/timeline/CaptureViewer.tsx && grep -qF 'export const ZOOM_MAX = 8;' shell/ui/src/components/timeline/CaptureViewer.tsx && grep -qF 'onDoubleClick={resetZoom}' shell/ui/src/components/timeline/CaptureViewer.tsx && grep -qF 'test("zoom steps and resets"' shell/ui/tests/zoom.spec.ts; then n=$((n+1)); else printf 'zoom-a-capture northstar leg failed: fit, 1x-8x zoom and reset\n' >&2; fi; if grep -qF 'stepWithin(day, row.capture_id, event.key === "ArrowRight" ? 1 : -1)' shell/ui/src/components/timeline/CaptureViewer.tsx && grep -qF 'if (event.key === "Escape")' shell/ui/src/components/timeline/CaptureViewer.tsx && grep -qF 'sameDayRows(filtered, viewing)' shell/ui/src/components/timeline/TimelineView.tsx && grep -qF 'test("arrow keys move within the day"' shell/ui/tests/zoom.spec.ts; then n=$((n+1)); else printf 'zoom-a-capture northstar leg failed: arrows walk day, Esc closes\n' >&2; fi; if t timeline::tests::timeline_row_carries_what_the_viewer_shows && grep -qF 'data-capture-metadata="true"' shell/ui/src/components/timeline/CaptureViewer.tsx && grep -qF 'invokeTauriAsync("capture_reveal", { captureId: row.capture_id })' shell/ui/src/components/timeline/CaptureViewer.tsx && grep -qF 'test("shows the row metadata and offers reveal"' shell/ui/tests/zoom.spec.ts; then n=$((n+1)); else printf 'zoom-a-capture northstar leg failed: metadata row and Reveal in Finder\n' >&2; fi; if t capture_store::tests::delete_one_forgets_only_the_named_capture && grep -qF 'import ConfirmDelete from "./ConfirmDelete";' shell/ui/src/components/timeline/CaptureViewer.tsx && grep -qF 'invokeTauriAsync("capture_delete", { captureId: row.capture_id })' shell/ui/src/components/timeline/CaptureViewer.tsx && grep -qF 'test("delete from the viewer runs the same confirm"' shell/ui/tests/zoom.spec.ts; then n=$((n+1)); else printf 'zoom-a-capture northstar leg failed: delete through typed confirm and close\n' >&2; fi; if test -s docs/evidence/2026-12-10/zoom-a-capture/ui-viewer.png; then n=$((n+1)); else printf 'zoom-a-capture northstar leg failed: ui-viewer.png\n' >&2; fi; echo "$n"; test "$n" -eq 6)` → one number on stdout, exit 0 only at the target (anchors itself to the repo root and prints `0` with a non-zero status if it cannot find it; each cargo leg requires the exact test name in `cargo test --lib -- --list` and `1 passed; 0 failed` in its run output; the three UI legs read the shipping `CaptureViewer.tsx`, `TimelineView.tsx` and `zoom.spec.ts` at the lines that do the work because a browser leg needs `pnpm install` and the worktree carries no `node_modules`; a failed leg is named on stderr, and a `--list` failure is named once)
- **Target:** 6
- **Last measured:** 6 — 2026-12-15

## 3. Requirements

- [x] R1 — When a Timeline card is clicked, the viewer shall show the **stored
  file's bytes** at full resolution — no crop, no re-encode, no resample — and
  shall refuse an id whose path leaves the capture store. · evidence:
  docs/evidence/2026-12-10/zoom-a-capture/R1.md
  - Serves: a 5.3× downscale being the only view the app offers.
  - Gate: `cd shell/src-tauri && cargo test --lib capture_original_serves_the_stored_bytes_and_refuses_escape` → `1 passed`
- [x] R2 — When the viewer opens, the image shall fit the window; ⌘+ / ⌘− /
  scroll / pinch shall step the zoom, the range shall be 1×–8×, and a
  double-click shall reset to fit. · evidence: docs/evidence/2026-12-11/zoom-a-capture/R2.md
  - Serves: no way to look closely at what was captured.
  - Gate: `cd shell/ui && pnpm exec playwright test tests/zoom.spec.ts -g "zoom steps and resets"` → `1 passed`
- [x] R3 — While the viewer is open, ← and → shall move to the previous and next
  capture **of the same day**, wrapping at the ends, and Esc shall close it
  without changing the Timeline's scroll position. · evidence: docs/evidence/2026-12-11/zoom-a-capture/R3.md
  - Serves: checking what was captured around the one you opened.
  - Gate: `cd shell/ui && pnpm exec playwright test tests/zoom.spec.ts -g "arrow keys move within the day"` → `1 passed`
- [x] R4 — While the viewer is open, it shall show the row's metadata — app,
  window title, scope, local time, pixel size and bytes — and shall offer Reveal
  in Finder for the stored file. · evidence: docs/evidence/2026-12-11/zoom-a-capture/R4.md
  - Serves: a picture with no provenance.
  - Gate: `cd shell/src-tauri && cargo test --lib timeline_row_carries_what_the_viewer_shows` → `1 passed`
- [x] R5 — The viewer shall delete the capture it is showing through the same
  type-DELETE confirmation as the Timeline, and shall close itself afterwards. · evidence: docs/evidence/2026-12-11/zoom-a-capture/R5.md
  - Serves: a destructive action reachable from a new surface without the guard
    the old one had.
  - Gate: `cd shell/ui && pnpm exec playwright test tests/zoom.spec.ts -g "delete from the viewer runs the same confirm"` → `1 passed`
- [x] R6 — The PRD shall show the viewer open on a region capture, at fit and at
  4×. · evidence: docs/evidence/2026-12-11/zoom-a-capture/R6.md
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-10/zoom-a-capture/ui-viewer.png` → exit 0

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. Because this
is a `surface: ui` PRD, every requirement also runs `cd shell/ui && pnpm build`
(tsc `--noEmit` and the Vite build) as part of that gate; R2, R3 and R5 name the
Playwright spec they add.

## 4. Visual

![The capture viewer at fit and at 4× on a region capture](docs/evidence/2026-12-10/zoom-a-capture/ui-viewer.png)

The stored 2560×1080 frame with its marked selection, opened from a Timeline
card: first fitted to the window, then at 4× with the metadata row visible.
Captured from the shipping UI once R1 and R2 land.

## 5. Out of scope

- Changing the Timeline thumbnail. It crops to the selection on purpose
  (`full-screen-capture-with-selected-area-marked` R3) and stays that way; the
  viewer is where the whole frame lives.
- Editing, annotating or re-marking a captured image.
- Video or live screenshots; a capture is one frame.
- Zooming the small panel thumbnail. The panel is 424 px wide by design.
- A gallery across days, or search inside a capture (that is OCR, a separate
  question).

## 6. History

- 2026-12-10 — PRD written after a full-screen capture could not be looked at:
  the largest image the app renders is a 480 px thumbnail.
- 2026-12-10 — R1 landed: `capture_original` serves the stored file byte for
  byte and refuses a record whose path leaves the store.
- 2026-12-10 — status set to `In progress`: R1 merged in [#72](https://github.com/Maxxoto/nova-ai/pull/72), the rest open.
- 2026-12-11 — R6 landed: `capture-design-screens.mjs` gained a `viewer` group
  and the PRD's image shows the viewer at fit and at 4× on a marked region
  capture. Every requirement is checked.
- 2026-12-11 — R5 landed: the Timeline's type-DELETE dialog became one shared component,
  the viewer deletes the frame it shows through it, and a new `capture_delete` removes one
  capture (image, sidecar, index row, cached thumbnails) and sweeps the memory refs that
  cited it.
- 2026-12-11 — R2 landed: a card opens the stored bytes at fit and steps 1×–8×.
- 2026-12-11 — R3 landed: ← and → walk the captures of the day the viewer was
  opened on, wrapping at both ends, and Esc closes it over an unmoved Timeline.
- 2026-12-11 — R2 landed: a card opens the viewer, the frame fits the window, ⌘+ / ⌘− / scroll /
  pinch step 1×–8× and a double-click resets to fit.
- 2026-12-11 — R4 landed: the viewer prints the row's app, window title, scope, local
  day and time, pixel size and bytes, and offers Reveal in Finder for the stored file
  through `capture_reveal` — the same confined path the viewer reads.
- 2026-12-15 — northstar job: the metric counts the six shipped viewer guarantees (stored
  bytes and confinement, fit/1×–8×/reset, day arrows and Esc, metadata and Reveal, typed
  delete and close, screenshot); ran the command on this Mac and measured `6` against the
  target `6`.
