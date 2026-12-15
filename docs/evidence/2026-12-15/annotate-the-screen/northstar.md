# Northstar — annotate-the-screen

- **Requirement:** northstar job — the built feature had no complete `## Northstar` metric.
- **Metric:** Count of the feature's seven shipped guarantees that hold: the sidecar parses typed, normalised draw ops beside the answer, drops and counts invalid ops, the shell maps ops onto the capture's display through the panel flip, the annotation layer is click-through above full-screen and never takes focus, colour/width/lifetime round-trip through Settings, ops fade and clear by lifetime or ⌥⇧D, and labels are spoken in draw order (R8's painter is blocked and not counted).
- **Target:** 7

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'annotate-the-screen northstar: cargo test --list failed, so none of the five rust legs ran\n' >&2; for t in annotations::tests::annotation_ops_map_to_display_points annotations::tests::annotation_layer_is_click_through annotations::tests::annotation_style_round_trips_through_settings annotations::tests::annotations_expire_after_their_ttl annotations::tests::annotations_speak_in_draw_order; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'annotate-the-screen northstar leg failed: %s\n' "$t" >&2; fi; done; for t in tests/unit/test_annotations.py::test_parses_the_draw_ops_from_the_scripted_answer tests/unit/test_annotations.py::test_drops_an_op_outside_the_screen; do if out=$(uv run pytest -q "$t" --disable-warnings 2>/dev/null) && printf '%s\n' "$out" | grep -q '^1 passed'; then n=$((n+1)); else printf 'annotate-the-screen northstar leg failed: %s\n' "$t" >&2; fi; done; echo "$n"; test "$n" -eq 7
```

## Output

```text
7
```

Exit status `0`.

## Verdict

PASS — measured `7` against target `7` on 2026-12-15.
