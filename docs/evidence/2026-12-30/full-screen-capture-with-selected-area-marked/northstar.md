# Northstar — full-screen-capture-with-selected-area-marked

- **Requirement:** `measure` job — the northstar was due a measurement (3 days since 2026-12-27).
- **Metric:** Count of the feature's four end-to-end guarantees that hold: the stored region image is the whole display frame, the selection is marked and the rest dimmed, the timeline thumbnail still shows the selection, and the model-facing image is downscaled to at most 1568 px while the stored file stays untouched
- **Target:** 4

## Command

Run from the repository root:

```bash
bash scripts/northstar/full-screen-capture-with-selected-area-marked.sh
```

## Output

```text
4
```

Exit status `0`.

## Verdict

PASS — measured `4` against target `4` on 2026-12-30.

## Refinement check (user-visible path)

At target, the run audited the feature's user-visible path: the overlay, the marked frame,
the timeline card, the panel context row and the sidecar handoff. The stored frame is marked
outlined/dimmed for the user, but the sidecar's capture block described a region only as
`region of <app> — "<title>"`; nothing told the model that the image is the whole display
with the user's selection outlined and the rest dimmed, so it could read the dim wash as
part of the app's UI. The capture block now appends that explanation whenever the looked-up
record carries a positive `selection` rect, and leaves plain region records (system picker
or an older capture) unmarked in the prompt.

- Red: the new test failed before the change:

```bash
uv run pytest -q tests/unit/test_sidecar.py -k "marked_selection"
```

```text
FAILED tests/unit/test_sidecar.py::test_capture_block_explains_the_marked_selection_on_a_region_frame
1 failed, 47 deselected, 8 warnings in 0.38s
```

- Green:

```bash
uv run pytest -q tests/unit/test_sidecar.py -k "capture_block or marked_selection"
```

```text
3 passed, 45 deselected, 8 warnings in 0.22s
```

The repository gate on the same tree:

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
175 passed, 10 warnings in 33.89s
ALL CHECKS PASSED
rust: 461 passed
GATE: PASS
```
