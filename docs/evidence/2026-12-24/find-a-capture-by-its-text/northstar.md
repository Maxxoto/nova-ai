# Northstar — find-a-capture-by-its-text

- **Requirement:** measure job — the PRD named a northstar command that was not
  checked in, so the metric had never been measured.
- **Metric:** Count of the feature's five shipped guarantees that hold: on-device
  extraction saves screen text with a capture and survives extraction failure, a
  `text` timeline query matches metadata and extracted text across the whole
  store with filters and paging, migration/rebuild/backfill/delete keep the text
  index in step, the timeline search box queries the shell and shows the matching
  screen-text snippet, and the committed visual proof shows the matched timeline.
- **Target:** 5

## Command

Run from the repository root:

```bash
bash scripts/northstar/find-a-capture-by-its-text.sh
```

## Output

```text
5
```

Exit status `0`.

## User-visible path audit

`TimelineView.tsx` sends the typed query to `timeline_list` with `filter.text`
and the existing paging (`limit`/`offset`), keeps the stale-response token guard,
restores the unfiltered first page through the clear control, and renders
`row.text_match` under the title of a card matched through recognized screen
text. The search placeholder and help line name screen text, and the timeline
surfaces have no dead or placeholder controls.

## Verdict

PASS — measured `5` against target `5` on 2026-12-24. No guarantee was short, so
no feature behaviour changed; the missing northstar command was added to run the
three Rust guarantees, the Playwright whole-store search test and check the
committed both-theme image linked from the PRD.
