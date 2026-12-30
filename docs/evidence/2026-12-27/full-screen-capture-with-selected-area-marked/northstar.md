# Northstar — full-screen-capture-with-selected-area-marked

- **Requirement:** `measure` job — the northstar was due a measurement (5 days since 2026-12-22).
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

PASS — measured `4` against target `4` on 2026-12-27.

## Refinement check (user-visible path)

At target, the run audited the feature's user-visible path: the region overlay, the stored
record, the timeline card and filter, and the sidecar handoff. A region capture still stored
`app: None, title: None` (`shell/src-tauri/src/overlay.rs`), so the timeline card fell back
to "Untitled capture", its scope line showed only "Region", and the app could not be matched
or filtered — the exact gap the PRD's problem section names. The overlay now snapshots the
frontmost eligible window behind it when it opens (`capture::region_window_context`, which
skips our own process via `frontmost_candidate`) and stores that app and title on the
capture; the system picker path takes the same snapshot. The record now names the work a
region was boxed from instead of claiming the app was unknown.

- Red: the new test in `shell/src-tauri/src/capture.rs` failed before the change:

```bash
cd shell/src-tauri && cargo test --lib capture::tests::region_context_names_the_frontmost_window_behind_our_own
```

```text
test capture::tests::region_context_names_the_frontmost_window_behind_our_own ... FAILED

thread 'capture::tests::region_context_names_the_frontmost_window_behind_our_own' (47002851) panicked at src/capture.rs:601:9:
assertion `left == right` failed: a region capture names the app and window behind the overlay
  left: (None, None)
 right: (Some("Preview"), Some("Oxidative phosphorylation"))

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 458 filtered out; finished in 0.00s
```

- Green:

```bash
cd shell/src-tauri && cargo test --lib capture::tests::region_context_names_the_frontmost_window_behind_our_own
```

```text
test capture::tests::region_context_names_the_frontmost_window_behind_our_own ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 458 filtered out; finished in 0.00s
```

The repository gate on the same tree:

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
162 passed, 10 warnings in 37.05s
ALL CHECKS PASSED
rust: 457 passed
GATE: PASS
```


## Review follow-up

The northstar command now lives in a checked-in script so the PRD and evidence cannot drift:

```bash
bash scripts/northstar/full-screen-capture-with-selected-area-marked.sh
```

```text
4
```

Exit status `0`.

The same review also added a hit-test for the committed region selection against window bounds
(`capture::region_context_in_rect`, pinned by
`capture::tests::region_context_in_rect_names_the_window_boxed_over_a_background_one`), moved
the system picker's window snapshot before the picker launches, and clarified the origin and
`panel:capture` payload docs. The targeted test and the repository gate on the final tree:

```bash
cd shell/src-tauri && cargo test --lib capture::tests::region_context_in_rect_names_the_window_boxed_over_a_background_one
```

```text
test capture::tests::region_context_in_rect_names_the_window_boxed_over_a_background_one ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 459 filtered out; finished in 0.00s
```

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
162 passed, 10 warnings in 31.32s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 458 passed
GATE: PASS
```
