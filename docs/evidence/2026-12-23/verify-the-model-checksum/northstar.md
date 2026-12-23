# Northstar — verify-the-model-checksum — 2026-12-23

- **PRD:** `docs/prd/verify-the-model-checksum.md`
- **Metric:** Count of the feature's five shipped guarantees that hold (pinned
  digest on every downloadable row, mismatched download discarded, matching
  download accepted, corrupted speech model refused, corrupted Kokoro
  model/voicepack refused)
- **Target:** 5

## Measurement

```bash
$ bash scripts/northstar/verify-the-model-checksum.sh
5
$ echo $?
0
```

Result: **5 / 5** — at target.

## Refinement audit (at target)

Auditing the feature's user-visible recovery path as the PRD's Problem section
describes it found a dead end: a corrupt speech model makes the engine refuse
with "no voice model downloaded — Settings → Models", but Settings still shows
the row as On-Device and offers no way to delete it. The shell already exposes
`stt_delete`, but nothing in the UI called it, so the only recovery remained
finding the models directory and deleting the file by hand.

The speech row now offers a **Remove** action for a downloaded model, wired to
`stt_delete`, and keeps the removed row picked so **Download** is one click
away. This is covered by a Playwright test that failed before the change
(`getByRole('button', { name: 'Remove' })` not found) and passes after it:

```bash
$ cd shell/ui && pnpm exec playwright test tests/model-download-error.spec.ts tests/settings-controls.spec.ts
...
  18 passed (5.6s)
```

Re-measured after the change:

```bash
$ bash scripts/northstar/verify-the-model-checksum.sh
5
```
