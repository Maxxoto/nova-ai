# Northstar — verify-the-model-checksum — 2026-12-31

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
describes it found a dead end on the second load path (R4): a corrupt Kokoro
model or voicepack makes the engine refuse with "Kokoro not downloaded —
Settings → Voice output", but Settings still reports the bundle On-Device and
offers no way to delete either file. The speech row gained a Remove action on
the 2026-12-23 measure; the voice bundle had no such recovery, and the shell's
delete command only resolved speech rows, even though the downloader accepts
both catalogues.

The voice row now offers a **Remove** action for an installed bundle, wired to
the shared `stt_delete` command (extended to resolve any downloadable row) for
both the Kokoro model and its voicepack, keeping the row ready for **Download**
once the files are gone. It is covered by two Playwright tests that failed
before the change (the TTS row had no Remove action) and pass after it:

```bash
$ cd shell/ui && pnpm exec playwright test tests/model-download-error.spec.ts -g "voice bundle"
# before the change: 2 failed
# after the change: 9 passed (whole file)
```

```bash
$ cd shell/ui && pnpm exec playwright test tests/
82 passed (9.7s)
```

Re-measured after the change:

```bash
$ bash scripts/northstar/verify-the-model-checksum.sh
5
$ echo $?
0
```

Repository gate on the branch:

```bash
$ bash ~/.orca/automations/nova-ai-loop/gate.sh
176 passed, 10 warnings in 39.84s
ALL CHECKS PASSED
rust: 461 passed
GATE: PASS
```
