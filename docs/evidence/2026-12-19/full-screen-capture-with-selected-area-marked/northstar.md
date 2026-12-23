# Northstar — full-screen-capture-with-selected-area-marked

- **Requirement:** `measure` job — the northstar was due a measurement (4 days since 2026-12-15).
- **Metric:** Count of the feature's four end-to-end guarantees that hold: the stored region image is the whole display frame, the selection is marked and the rest dimmed, the timeline thumbnail still shows the selection, and the model-facing image is downscaled to at most 1568 px while the stored file stays untouched
- **Target:** 4

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) && cd "$root" && list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" && for t in overlay::tests::region_keeps_the_whole_display overlay::tests::selection_is_marked_and_the_rest_dimmed timeline::tests::region_thumbnail_shows_the_selection; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); fi; done; uv run pytest -q tests/unit/test_sidecar.py -k capture_image_is_downscaled_for_the_model >/dev/null 2>&1 && n=$((n+1)); echo "$n"; test "$n" -eq 4
```

## Output

```text
4
```

Exit status `0`.

## Verdict

PASS — measured `4` against target `4` on 2026-12-19.

## Refinement check (user-visible path)

At target, the run audited the feature's user-visible path — the region overlay, the
timeline thumbnail, and the capture controls in Settings. The Settings window carried a
dead `#autocapture` section tagged `Coming Soon` with three inert app rows, promising an
auto-capture list that no shell setting stores or enforces (`docs/prd/honour-the-pause-switch.md:268`,
`docs/rfc/RFC-0017-honour-the-pause-switch.md:136`). A "Coming Soon" placeholder is not a
finished control, so the dead section was removed; every remaining Settings control is
wired to `set_settings`.

- Red: `shell/ui/tests/settings-controls.spec.ts` failed against the shipping Settings
  window with `getByText('Coming Soon')` resolving to 1 element (`Expected: 0`,
  `Received: 1`).
- Green: the same test passes after removing the section
  (`1 passed (4.1s)`), and `pnpm --dir shell/ui build` (`tsc --noEmit && vite build`)
  succeeds inside the Playwright web server.

The repository gate on the same tree:

```text
GATE: PASS
```
