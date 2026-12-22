# Northstar — full-screen-capture-with-selected-area-marked

- **Requirement:** `measure` job — the northstar was due a measurement (3 days since 2026-12-19).
- **Metric:** Count of the feature's four end-to-end guarantees that hold: the stored region image is the whole display frame, the selection is marked and the rest dimmed, the timeline thumbnail still shows the selection, and the model-facing image is downscaled to at most 1568 px while the stored file stays untouched
- **Target:** 4

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) && cd "$root" && list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" && for t in overlay::tests::region_keeps_the_whole_display overlay::tests::selection_is_marked_and_the_rest_dimmed timeline::tests::region_thumbnail_shows_the_selection; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); fi; done; out=$(uv run pytest -q tests/unit/test_sidecar.py::test_capture_image_is_downscaled_for_the_model 2>/dev/null) && printf '%s\n' "$out" | grep -qE '^1 passed([^0-9]|$)' && n=$((n+1)); echo "$n"; test "$n" -eq 4
```

## Output

```text
4
```

Exit status `0`.

## Verdict

PASS — measured `4` against target `4` on 2026-12-22.

## Refinement check (user-visible path)

At target, the run audited the feature's user-visible path: the region overlay, the result
panel that opens after a region capture, the timeline thumbnail and the sidecar handoff.
Storing the whole display frame with the selection marked left the runtime `CurrentCapture`
reporting the whole frame's pixel size at the **selection's** origin, so the panel's default
"near" placement anchored against a display-sized rect instead of the box the user dragged,
and the context row reported the full display dimensions instead of the boxed size
(`shell/src-tauri/src/ask.rs`, `shell/src-tauri/src/overlay.rs`). The selection the feature
already stores on the record (`Selection`) is now what `CurrentCapture::cg_rect` uses for
placement and what `capture_event` reports for the context row, while the image frame origin
passed to `set_current_capture` is the monitor origin rather than the selection origin.

- Red: the two new tests in `shell/src-tauri/src/ask.rs` failed before the fix:

```bash
cd shell/src-tauri && cargo test --lib ask::tests::region_panel_anchor_follows_the_selection_not_the_whole_marked_frame
```

```text
test ask::tests::region_panel_anchor_follows_the_selection_not_the_whole_marked_frame ... FAILED

thread 'ask::tests::region_panel_anchor_follows_the_selection_not_the_whole_marked_frame' panicked at src/ask.rs:1356:9:
assertion `left == right` failed: the panel anchors beside the boxed region, not the whole marked display
  left: (100.0, 200.0, 1512.0, 982.0)
 right: (300.0, 350.0, 200.0, 150.0)

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 362 filtered out; finished in 0.00s
```

```bash
cd shell/src-tauri && cargo test --lib ask::tests::capture_event_reports_the_selection_footprint_for_a_marked_region
```

```text
test ask::tests::capture_event_reports_the_selection_footprint_for_a_marked_region ... FAILED

thread 'ask::tests::capture_event_reports_the_selection_footprint_for_a_marked_region' panicked at src/ask.rs:756:9:
assertion `left == right` failed
  left: Number(3024)
 right: Number(400)

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 362 filtered out; finished in 0.00s
```

- Green:

```bash
cd shell/src-tauri && cargo test --lib ask::tests
```

```text
test result: ok. 28 passed; 0 failed; 0 ignored; 0 measured; 335 filtered out; finished in 0.07s
```

The repository gate on the same tree:

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
134 passed, 10 warnings in 24.30s
ALL CHECKS PASSED
rust: 361 passed
GATE: PASS
```
