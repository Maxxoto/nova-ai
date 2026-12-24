# Northstar — start-a-research-job

- **Metric:** Count of the three end-to-end guarantees that hold: the tray offers a working `Research…` entry that opens a focused question window, submitting a typed question sends `research.start` and shows the panel while a blank question is refused and Esc cancels without starting, and the committed capture shows the question window
- **Command:** `bash scripts/northstar/start-a-research-job.sh`
- **Target:** 3
- **Measured:** 3 — 2026-12-24

## Output

```
$ bash scripts/northstar/start-a-research-job.sh
3
$ echo $?
0
```

## Legs

1. `research::tests::the_tray_offers_a_research_entry_point` (`cargo test --lib`) → 1 passed
2. `research::tests::starting_research_hides_the_question_window_and_shows_the_panel` (`cargo test --lib`) and `tests/research-window.spec.ts` (`pnpm --dir shell/ui exec playwright test`) → 3 passed
3. `docs/evidence/2026-12-24/start-a-research-job/ui-research-question.png` is committed, non-empty, and embedded in `docs/prd/start-a-research-job.md`

- **Verdict:** PASS — the missing northstar command was added and printed `3`, exit 0, at the target.
