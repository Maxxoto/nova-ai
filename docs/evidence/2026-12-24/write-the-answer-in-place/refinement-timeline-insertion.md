# Timeline shows where an inserted answer went

- **Feature:** `write-the-answer-in-place` (`docs/prd/write-the-answer-in-place.md`, R8)
- **QA issue:** #241 — timeline does not show the recorded insertion target or method
- **Change:** the Timeline card and the capture viewer now render the capture's
  stored `inserted` record as `Written to <target_app> · <method>` (method shown
  as `Accessibility` / `Clipboard`); a capture with no insertion renders no line.
- **Test:** `pnpm --dir shell/ui exec playwright test tests/timeline-insertion.spec.ts`
  fails before the change (no `[data-inserted]` line) and passes after it.
- **Visual evidence:** `ui-timeline-insertion.png` — the Timeline in the dawn and
  night themes with the inserted capture's line and an untouched capture beside it.

## Commands and output

```text
$ pnpm --dir shell/ui exec playwright test tests/timeline-insertion.spec.ts --reporter=list
Running 1 test using 1 worker

  ✓  1 [chromium] › tests/timeline-insertion.spec.ts:51:1 › a timeline card and viewer say where an inserted answer went (346ms)

  1 passed (4.2s)

$ node shell/ui/scripts/capture-design-screens.mjs --only timeline-insertion \
    --base-url http://localhost:4173 --out docs/evidence/2026-12-24/write-the-answer-in-place
docs/evidence/2026-12-24/write-the-answer-in-place/ui-timeline-insertion.png (2136x3118)
```

**Verdict:** The inserted-answer provenance is now visible on the timeline card
and in the viewer, in both themes.
