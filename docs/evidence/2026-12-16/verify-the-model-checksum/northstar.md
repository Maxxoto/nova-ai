# Northstar — verify-the-model-checksum

- **Requirement:** northstar job — the built feature had no complete `## Northstar` metric.
- **Metric:** Count of the feature's five shipped guarantees that hold: every downloadable row publishes its digest at a pinned revision, a mismatched download is discarded without leaving a model or part file, a matching download still becomes the model, a corrupted speech model is refused before the engine opens with expected beside actual in the log, and a corrupted Kokoro model or voicepack is refused the same way.
- **Target:** 5

## Command

Run from the repository root:

```bash
bash scripts/northstar/verify-the-model-checksum.sh
```

## Output

```text
5
```

Exit status `0`.

## Verdict

PASS — measured `5` against target `5` on 2026-12-16.

The repository gate on the same tree:

```text
126 passed, 10 warnings in 21.67s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 346 passed
GATE: PASS
```
