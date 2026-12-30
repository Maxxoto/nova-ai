# Northstar — contextual-meeting-notes

- **Requirement:** measure job — the northstar was due a measurement (7 days since 2026-12-23), and the command the PRD named was not checked in.
- **Metric:** Count of the six guarantees that hold on the 60 s Project Atlas meeting fixture: overlap duplicates removed with citations kept, source/speaker labels on transcript lines, Summary/Decisions/Action items populated with owners/deadlines, every claim cites a real chunk, live stop writes the structured note into the vault, offline mode produces a structured note with no model call
- **Target:** 6

## Command

Run from the repository root:

```bash
bash scripts/verify-meeting-context-notes.sh
```

## Output

Re-ran the command above on this branch on 2026-12-30 after adding the missing script:

```text
6
```

Exit status `0`.

## What changed

- `scripts/verify-meeting-context-notes.sh` — the northstar command named by the PRD was
  absent, so the metric could not run at all. The script runs the six fixture gates: R1
  overlap dedupe/citations pytest, R2 transcript source-label cargo test, R3 context
  summary pytest, R4 citation-grounding pytest, R5 live stop structured-note cargo test,
  and R6 offline model-free pytest. It prints one number on stdout and exits 0 only at 6;
  failures are named on stderr.

## Audit

Audited the feature's user-visible path: the Settings → Meetings `Meeting context summary`
switch reads and writes `meeting_context_summary` through `set_settings` and
`meeting_capture.rs` reads that setting at stop, and the live stop path writes the
structured note into the configured vault daily note with the flat note as fallback. No
dead control or friction was found.

## Verdict

PASS — measured `6` against target `6` on 2026-12-30.
