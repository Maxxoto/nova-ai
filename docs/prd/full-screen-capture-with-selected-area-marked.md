---
feature: full-screen-capture-with-selected-area-marked
branch: feat/full-screen-capture-with-selected-area-marked
base: stage
rfc: docs/rfc/RFC-0003-screen-capture.md
surface: shell
order: 40
depends: []
---

# Send the whole screen, with the selection marked

- **Owner:** Maxxoto
- **Status:** Implemented (2026-12-08) — 4/4 requirements ticked, merged in [#26](https://github.com/Maxxoto/nova-ai/pull/26); evidence in [`docs/evidence/2026-12-09/full-screen-capture-with-selected-area-marked/`](../evidence/2026-12-09/full-screen-capture-with-selected-area-marked/)
- **Refs:** `shell/src-tauri/src/overlay.rs:251-267` (the crop that is stored),
  `:193` (the full frame that is thrown away) · `shell/src-tauri/src/timeline.rs:217-230`
  (thumbnail path) · `src/app/interfaces/sidecar/server.py:550-557` (image handed to the
  model as-is) · RFC-0003 line 112 (downscale, original untouched) · RFC-0003 §4.5

## 1. Problem

A region capture keeps only the rectangle the user dragged. The full display frame is
grabbed, cropped, and the frame is dropped on the same line:

```rust
let (cx, cy, cw, ch) = crop_rect(x, y, w, h, target.scale, image.width(), image.height())  // :251
let cropped = xcap::image::imageops::crop_imm(&image, cx, cy, cw, ch).to_image();           // :254
let png = crate::capture::encode_png(cropped.as_raw(), cw, ch)                             // :255
```

That cropped PNG is the only image stored, so it is the only image the sidecar has to send
(`server.py:550-557` base64s `abs_path` unchanged). Three consequences, all observed in the
product:

1. **The model has no context around the box.** A chart boxed without its axis title, a
   paragraph boxed without the sentence above it, a dialog boxed without the app it belongs
   to — the answer can only describe the pixels inside the rectangle. "What does this graph
   show?" gets the bars, not"…against week 12", and the app/window name is unavailable
   (`app: None, title: None` at `overlay.rs:266`).
2. **Nothing says where the user was pointing.** Because the crop *is* the image, the model
   cannot tell a deliberate 200×80 selection from a full screenshot — every capture looks
   like the whole world.
3. **The vision budget is unpoliced.** RFC-0003 line 112 says the handoff downscales to a
   "Max edge ~1568 px class … original stays on disk untouched", but nothing implements it:
   the sidecar sends the stored bytes unchanged. Today the crop is small enough that nobody
   notices; a full 3024×1964 frame is not, so the change below cannot ship without it.

**Cost:** the user boxes the one thing they care about and pays for an answer that cannot
mention anything around it — the single most common question ("what is this showing?") is
answered with less context than a screenshot of the whole window would have given.

## 2. Solution

Store the whole display frame with the selection drawn on it — outline plus dimmed outside —
and hand that to the model, so it reads the full screen and knows exactly what was boxed. Keep
the selection rect on the record (it is already computed: `overlay.rs:251`) so the timeline
thumbnail still shows what the user pointed at, and downscale the model-facing image to the
RFC-0003 budget so the wider frame does not become a wider bill.

| Rejected | Reason |
| --- | --- |
| Send two images (crop for detail, frame for context) | Doubles the image tokens on every ask and every vision request has an image count limit; one marked image carries both facts |
| Keep the crop and add a caption of the window title | The title is the cheapest context, not the useful one — layout, neighbouring text and scale are what the model is missing |
| Mark only the border, leave the rest at full brightness | With no dimming the rectangle competes with the screen for attention; the dim is what makes "this is the part that matters" unambiguous |
| Send the frame only when the model asks for it | Costs an extra round-trip and a tool step against the 3-step budget to reach information the capture already had |
| Crop in the sidecar from a stored full frame | The frame would then be stored twice (full + crop) and the rectangle is already known at capture time |

## Northstar

- **Metric:** Count of the feature's four end-to-end guarantees that hold: the stored region image is the whole display frame, the selection is marked and the rest dimmed, the timeline thumbnail still shows the selection, and the model-facing image is downscaled to at most 1568 px while the stored file stays untouched
- **Command:** `bash scripts/northstar/full-screen-capture-with-selected-area-marked.sh` → one number on stdout, exit 0 only when the count equals the target (anchors itself to the repo root and prints `0` with a non-zero status when it cannot find it; each cargo leg requires its exact test name in `cargo test --lib -- --list` and runs it with `--exact`, requiring `1 passed; 0 failed` in its run output, and the pytest leg requires the exact node id and a `1 passed` result line)
- **Target:** 4
- **Last measured:** 4 — 2026-12-30

## 3. Requirements

- [x] R1 — When a region capture is committed, the stored image shall be the whole display
  frame, not the selection crop. · evidence:
  docs/evidence/2026-12-09/full-screen-capture-with-selected-area-marked/R1.md
  - Serves: the model having no context around the selection.
  - Gate: `cd shell/src-tauri && cargo test --lib overlay::tests::region_keeps_the_whole_display` → `1 passed`
- [x] R2 — When that frame is stored, the selection shall be marked — an outline plus a dimmed
  area outside it — so the part the user pointed at is unmistakable. · evidence:
  docs/evidence/2026-12-09/full-screen-capture-with-selected-area-marked/R2.md
  - Serves: nothing in the image saying where the user was pointing.
  - Gate: `cd shell/src-tauri && cargo test --lib overlay::tests::selection_is_marked_and_the_rest_dimmed` → `1 passed`
- [x] R3 — When the capture is shown in the timeline, its thumbnail shall still show the
  selection, not the whole display. · evidence:
  docs/evidence/2026-12-09/full-screen-capture-with-selected-area-marked/R3.md
  - Serves: the timeline turning into a wall of full screenshots.
  - Gate: `cd shell/src-tauri && cargo test --lib timeline::tests::region_thumbnail_shows_the_selection` → `1 passed`
- [x] R4 — When a capture image is handed to the model, it shall be downscaled to at most
  1568 px on its long edge, while the file on disk stays untouched. · evidence:
  docs/evidence/2026-12-09/full-screen-capture-with-selected-area-marked/R4.md
  - Serves: the unpoliced vision budget RFC-0003 line 112 already specifies.
  - Gate: `uv run pytest -q tests/unit/test_sidecar.py -k capture_image_is_downscaled_for_the_model` → `1 passed`

### Baseline gate

Every requirement also satisfies the repository gate: `bash ~/.orca/automations/nova-ai-loop/gate.sh`
prints `GATE: PASS`.

R1–R3 are Rust and the baseline gate does not build the shell, so the `cargo test` line above
is the gate. A tree without `shell/src-tauri/resources/brain` cannot build the crate (the
Tauri build script refuses a missing bundle resource); a run that hits that records it as a
blocker rather than ticking a box.

## 4. Out of scope

- Window and fullscreen captures: they are already the whole surface and need no marking.
- The system picker path (`capture.rs:254`, `lib.rs:392`), which uses `/usr/sbin/screencapture -i`
  and never learns the rect it grabbed; the overlay path (`overlay.rs`) is the one that can.
- Blurring, redacting or masking anything outside the selection. Dimming is a visual cue, not
  a privacy filter — the frame is stored locally like any other capture and can be purged with
  the existing delete-all control.
- OCR, multi-display stitching, and re-marking captures already on disk.
- Where the marked frame is drawn (separate file, or the same `path` in the record); the
  store's schema is R1's implementation detail, not a requirement here.

## 5. History

- 2026-12-09 — R4 landed: the sidecar attaches `capture_image.for_model(path)`, which
  resamples a frame over the 1568 px budget through macOS' `sips` (no package can be added)
  and never writes the stored file; a failure logs and hands the original over.
- 2026-12-09 — R3 landed: the region rect is on the record (`Selection`, `sel_x..sel_h`, with
  a migration for indexes written before it) and `thumbnail_png` crops the stored frame back
  to it, so the timeline row is the box the user dragged instead of the dimmed whole display.
- 2026-12-09 — R2 landed: `mark_selection` draws the overlay's own look on the stored frame
  — `{colors.primary}` outline, `{colors.overlay-dim}` outside — and `region_marked_png` is
  what `commit` stores.
- 2026-12-09 — R1 landed: `overlay.rs` stores the whole frame through `region_frame_png`;
  `crop_rect` now only rejects a stray click and anchors the panel.
- 2026-12-08 — PRD written from the crop at `overlay.rs:251-255` and the un-downscaled handoff
  at `server.py:550-557`.
- 2026-12-08 — status set to `Implemented`: the record now says what merged, not what was ready to merge.
- 2026-12-15 — northstar job: defined the metric as the four end-to-end guarantees (whole frame stored, selection marked and rest dimmed, thumbnail shows the selection, model image downscaled to 1568 px with the stored file untouched), ran the command on this Mac and measured `4` against the target `4`.
- 2026-12-15 — northstar command tightened after review: each cargo leg now asserts its exact test name appears in `cargo test --lib -- --list` before counting, so a renamed or missing test can no longer count as passing; and the command anchors itself to `git rev-parse --show-toplevel`, so it no longer depends on the caller's working directory. Re-measured: `4`, exit 0.
- 2026-12-15 — northstar command tightened again after review: each cargo leg now also requires `test result: ok. 1 passed; 0 failed` in its run output, so an ignored test can no longer count while running nothing, and `n=0` is hoisted above the repo-root anchor so the command prints a number even outside a git work tree. Re-measured: `4`, exit 0.
- 2026-12-19 — measure job: re-ran the northstar command, recorded `4` against the target `4`, and removed the dead `Coming Soon` auto-capture placeholder from the Settings capture tab (the shell stores and enforces no per-app auto-capture list) with `shell/ui/tests/settings-controls.spec.ts` failing before and passing after.
- 2026-12-22 — measure job: re-ran the northstar command, recorded `4` against the target `4`, and fixed the region capture's user-visible anchor: `CurrentCapture::cg_rect` and `capture_event` follow the stored `Selection` instead of the whole marked display, so the result panel lands beside the box the user dragged and names its dimensions; two tests in `shell/src-tauri/src/ask.rs` failed before and pass after.
- 2026-12-27 — measure job: re-ran the northstar command, recorded `4` against the target `4`, and named the work a region was boxed from: the overlay snapshots the frontmost window behind it (`region_window_context`, own process excluded) and stores its app and title, so the timeline card no longer falls back to "Untitled capture" and the app can be filtered; one test in `shell/src-tauri/src/capture.rs` failed before and passes after.
- 2026-12-27 — review follow-up: moved the duplicated northstar one-liner into `scripts/northstar/full-screen-capture-with-selected-area-marked.sh` and re-measured `4`, exit 0; a region capture (`overlay.rs`) now hit-tests its committed box against on-screen window bounds so a box over a background window or another display names the window actually boxed, the system picker snapshots the frontmost window before the picker takes focus, and the `Captured` origin and `capture_event` docs state what each value is used for.
- 2026-12-30 — measure job: re-ran the northstar command, recorded `4` against the target `4`, and made the sidecar tell the model that a marked region frame is the whole display with the user's selection outlined and the rest dimmed (`server.py` `_capture_block`), so the dim wash is not read as UI; one test in `tests/unit/test_sidecar.py` failed before and passes after.
