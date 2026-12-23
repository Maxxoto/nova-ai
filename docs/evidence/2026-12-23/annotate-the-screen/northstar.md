# Northstar — annotate-the-screen

- **Requirement:** `measure` job — the northstar was due a measurement (3 days since 2026-12-20).
- **Metric:** Count of the feature's seven shipped guarantees that hold: the sidecar parses typed, normalised draw ops beside the answer, drops and counts invalid ops, the shell maps ops onto the capture's display through the panel flip, the annotation layer is click-through above full-screen and never takes focus, colour/width/lifetime round-trip through Settings, ops fade and clear by lifetime or ⌥⇧D, and labels are spoken in draw order (R8's painter is blocked and not counted).
- **Target:** 7

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'annotate-the-screen northstar: cargo test --list failed, so none of the five rust legs ran\n' >&2; for t in annotations::tests::annotation_ops_map_to_display_points annotations::tests::annotation_layer_is_click_through annotations::tests::annotation_style_round_trips_through_settings annotations::tests::annotations_expire_after_their_ttl annotations::tests::annotations_speak_in_draw_order; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'annotate-the-screen northstar leg failed: %s\n' "$t" >&2; fi; done; for t in tests/unit/test_annotations.py::test_parses_the_draw_ops_from_the_scripted_answer tests/unit/test_annotations.py::test_drops_an_op_outside_the_screen; do if out=$(uv run pytest -q "$t" --disable-warnings 2>/dev/null) && printf '%s\n' "$out" | grep -q '^1 passed'; then n=$((n+1)); else printf 'annotate-the-screen northstar leg failed: %s\n' "$t" >&2; fi; done; echo "$n"; test "$n" -eq 7
```

## Output

Re-run on 2026-12-23 on this tree (branch synced to current `origin/stage`):

```text
7
```

Exit status `0`.

## Usability audit

The northstar is at target (`7`), so the feature's user-visible path was audited as a
user would. The Settings → Annotations section has three controls — annotation colour,
stroke width and lifetime — each reading the saved value from `get_settings`, writing
the full profile through `set_settings`, restoring on reopen, and normalising through
the same bounds as the shell. The existing Playwright gate still passes on the synced
tree:

```text
$ cd shell/ui && pnpm exec playwright test tests/annotation-settings.spec.ts --reporter=list
  ✓  2 [chromium] › tests/annotation-settings.spec.ts:86:1 › annotation controls fall back to the shell defaults and clamp a bad lifetime (408ms)
  ✓  1 [chromium] › tests/annotation-settings.spec.ts:11:1 › annotation controls save colour, width and lifetime and restore them (452ms)

  2 passed (4.3s)
```

No dead control or friction was found, so no further code change was needed for this
audit. The branch also carries its previously pushed dedupe fix (`fcd9722`,
`annotations.py` + `test_annotations.py`) which had not reached `stage`.

## Gate

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```text
141 passed, 10 warnings in 29.63s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 372 passed
GATE: PASS
```

Verdict: PASS — measured `7` against target `7` on 2026-12-23; the feature's Settings
controls remain wired end to end and no refinement was needed.
