# Northstar — find-a-capture-by-its-text

- **Requirement:** measure job — the northstar's `Last measured` was 7 days old
  (2026-12-24), so this run re-measured it and audited the feature's visible path.
- **Metric:** Count of the feature's five shipped guarantees that hold: on-device
  extraction saves screen text with a capture and survives extraction failure, a
  `text` timeline query matches metadata and extracted text across the whole store
  with filters and paging, migration/rebuild/backfill/delete keep the text index in
  step, the timeline search box queries the shell and shows the matching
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

The timeline search box still promises "day" (`Filter by app, window, capture id,
day, or screen text…` and its help line), but after the whole-store `text` query
replaced the browser filter, the shell matched only `capture_id`, `app`,
`window_title` and `ocr_text`. Typing a day such as `2026-12-31` or the displayed
`Thu · Dec 31` header returned no results, regressing the day search the old
client-side filter supported.

The R2 test was extended first and failed (`left: []`, right: the five captures on
that day), then `CaptureStore::timeline`'s text match gained the local day key and
the displayed day label (`day_label`, matching `formatDayLabel`), covered by the
extended R2 test and a new `day_label_matches_the_timeline_header` unit test.

## Gate

`bash ~/.orca/automations/nova-ai-loop/gate.sh`

```text
175 passed, 10 warnings in 35.53s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 444 passed
GATE: PASS
```

**Verdict:** PASS — measured `5` against target `5` on 2026-12-31, with the search
box's day promise restored and covered by test.
