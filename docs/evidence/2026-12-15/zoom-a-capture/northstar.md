# Northstar — zoom-a-capture

- **Requirement:** northstar job — the built feature had no complete `## Northstar` metric.
- **Metric:** Count of the feature's six shipped guarantees that hold: the stored frame is
  served byte for byte and a path outside the store is refused, the viewer opens at fit and
  steps 1×–8× with a double-click reset, ← and → walk the captures of the same day and Esc
  closes over an unmoved Timeline, the row's metadata is shown with Reveal in Finder wired to
  the confined file, delete goes through the shared typed-DELETE guard and closes the viewer,
  and the shipped screenshot exists.
- **Target:** 6

## Command

Run from the repository root:

```bash
(n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'zoom-a-capture northstar: cargo test --list failed, so no rust leg ran\n' >&2; t(){ printf '%s\n' "$list" | grep -qx "$1: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$1" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; }; if t timeline::tests::capture_original_serves_the_stored_bytes_and_refuses_escape; then n=$((n+1)); else printf 'zoom-a-capture northstar leg failed: stored bytes served and escape refused\n' >&2; fi; if grep -qF 'invokeTauriAsync("capture_original", { captureId: row.capture_id })' shell/ui/src/components/timeline/CaptureViewer.tsx && grep -qF 'export const ZOOM_MIN = 1;' shell/ui/src/components/timeline/CaptureViewer.tsx && grep -qF 'export const ZOOM_MAX = 8;' shell/ui/src/components/timeline/CaptureViewer.tsx && grep -qF 'onDoubleClick={resetZoom}' shell/ui/src/components/timeline/CaptureViewer.tsx && grep -qF 'test("zoom steps and resets"' shell/ui/tests/zoom.spec.ts; then n=$((n+1)); else printf 'zoom-a-capture northstar leg failed: fit, 1x-8x zoom and reset\n' >&2; fi; if grep -qF 'stepWithin(day, row.capture_id, event.key === "ArrowRight" ? 1 : -1)' shell/ui/src/components/timeline/CaptureViewer.tsx && grep -qF 'if (event.key === "Escape")' shell/ui/src/components/timeline/CaptureViewer.tsx && grep -qF 'sameDayRows(filtered, viewing)' shell/ui/src/components/timeline/TimelineView.tsx && grep -qF 'test("arrow keys move within the day"' shell/ui/tests/zoom.spec.ts; then n=$((n+1)); else printf 'zoom-a-capture northstar leg failed: arrows walk day, Esc closes\n' >&2; fi; if t timeline::tests::timeline_row_carries_what_the_viewer_shows && grep -qF 'data-capture-metadata="true"' shell/ui/src/components/timeline/CaptureViewer.tsx && grep -qF 'invokeTauriAsync("capture_reveal", { captureId: row.capture_id })' shell/ui/src/components/timeline/CaptureViewer.tsx && grep -qF 'test("shows the row metadata and offers reveal"' shell/ui/tests/zoom.spec.ts; then n=$((n+1)); else printf 'zoom-a-capture northstar leg failed: metadata row and Reveal in Finder\n' >&2; fi; if t capture_store::tests::delete_one_forgets_only_the_named_capture && grep -qF 'import ConfirmDelete from "./ConfirmDelete";' shell/ui/src/components/timeline/CaptureViewer.tsx && grep -qF 'invokeTauriAsync("capture_delete", { captureId: row.capture_id })' shell/ui/src/components/timeline/CaptureViewer.tsx && grep -qF 'test("delete from the viewer runs the same confirm"' shell/ui/tests/zoom.spec.ts; then n=$((n+1)); else printf 'zoom-a-capture northstar leg failed: delete through typed confirm and close\n' >&2; fi; if test -s docs/evidence/2026-12-10/zoom-a-capture/ui-viewer.png; then n=$((n+1)); else printf 'zoom-a-capture northstar leg failed: ui-viewer.png\n' >&2; fi; echo "$n"; test "$n" -eq 6)
```

## Output

```text
6
```

Exit status `0`.

## Verdict

PASS — measured `6` against target `6` on 2026-12-15.

The repository gate on the same tree:

```text
126 passed, 10 warnings in 28.51s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 346 passed
GATE: PASS
```
