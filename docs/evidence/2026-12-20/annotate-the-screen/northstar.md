# Northstar — annotate-the-screen

- **Requirement:** `measure` job — the northstar was due a measurement (5 days since 2026-12-15).
- **Metric:** Count of the feature's seven shipped guarantees that hold: the sidecar parses typed, normalised draw ops beside the answer, drops and counts invalid ops, the shell maps ops onto the capture's display through the panel flip, the annotation layer is click-through above full-screen and never takes focus, colour/width/lifetime round-trip through Settings, ops fade and clear by lifetime or ⌥⇧D, and labels are spoken in draw order (R8's painter is blocked and not counted).
- **Target:** 7

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'annotate-the-screen northstar: cargo test --list failed, so none of the five rust legs ran\n' >&2; for t in annotations::tests::annotation_ops_map_to_display_points annotations::tests::annotation_layer_is_click_through annotations::tests::annotation_style_round_trips_through_settings annotations::tests::annotations_expire_after_their_ttl annotations::tests::annotations_speak_in_draw_order; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'annotate-the-screen northstar leg failed: %s\n' "$t" >&2; fi; done; for t in tests/unit/test_annotations.py::test_parses_the_draw_ops_from_the_scripted_answer tests/unit/test_annotations.py::test_drops_an_op_outside_the_screen; do if out=$(uv run pytest -q "$t" --disable-warnings 2>/dev/null) && printf '%s\n' "$out" | grep -q '^1 passed'; then n=$((n+1)); else printf 'annotate-the-screen northstar leg failed: %s\n' "$t" >&2; fi; done; echo "$n"; test "$n" -eq 7
```

## Output

Re-run on 2026-12-20 on this tree:

```text
7
```

Exit status `0`.

## Usability audit and refinement

The northstar was already at target (`7`), so the feature's user-visible path was audited as
a user would. R5's annotation colour, stroke width and lifetime existed in
`settings.rs` / `annotations.rs` and round-tripped through `set_settings`, but the Settings
window drew no control for any of them: changing how answers draw still meant hand-editing
`settings.json`.

Settings now has an **Annotations** section with three working controls:

- **Annotation colour** — the fixed palette (`red`, `amber`, `green`, `blue`, `white`).
- **Stroke width** — `thin`, `medium`, `thick`.
- **Lifetime** — 3/6/10/15/30 seconds plus any hand-edited stored value shown as itself.

Each picker reads the saved value from `get_settings`, writes the full profile through
`set_settings`, restores on reopen, and normalises through the same bounds the shell uses
(unknown tokens fall back to `red` / `medium`, lifetime clamped to 500..30000 ms).

Red first — before the section existed, the test failed because the selector was absent:

```text
$ cd shell/ui && pnpm exec playwright test tests/annotation-settings.spec.ts --reporter=list
  ✘  1 [chromium] › tests/annotation-settings.spec.ts:11:1 › annotation controls save colour, width and lifetime and restore them
    Error: expect(locator).toHaveValue(expected) failed
    Locator: getByLabel('Annotation colour')
    Expected: "amber"
    Error: element(s) not found
```

After the change, the new spec and the existing Settings controls spec are green:

```text
$ cd shell/ui && pnpm exec playwright test tests/annotation-settings.spec.ts tests/settings-controls.spec.ts --reporter=list
  7 passed (4.6s)
```

The visible section was captured from the shipping UI with the repo's own generator:

```bash
pnpm --dir shell/ui dev --port 5296
node shell/ui/scripts/capture-design-screens.mjs --only annotations \
  --out docs/evidence/2026-12-20/annotate-the-screen --base-url http://localhost:5296
```

```text
docs/evidence/2026-12-20/annotate-the-screen/ui-annotations-row.png (1568x694)
```

## Gate

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
132 passed, 10 warnings in 22.08s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 356 passed
GATE: PASS
```

Verdict: PASS — measured `7` against target `7` on 2026-12-20; the Settings window now lets
a person choose annotation colour, stroke width and lifetime end to end instead of only
storing them in `settings.json`.
