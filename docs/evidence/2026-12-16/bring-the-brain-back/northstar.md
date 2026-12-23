# Northstar — bring-the-brain-back

- **Requirement:** northstar job — the built feature had no complete `## Northstar` metric.
- **Metric:** Count of the feature's nine shipped recovery guarantees whose proof holds on
  this tree: the supervisor announces the link leaving and returning, the wire event names
  and payloads match what the panel listens for, a restart after giving up supervises again
  with a fresh budget, the resting banner shows both phases in their own words above the
  answer with the coming-back action disabled and the stopped action live, the spent-budget
  banner's Restart asks the shell for a restart, a refused ask ends in the resting banner
  with Retry requesting a restart and no queued ask, a Retry while a restart is scheduled
  sends nothing, an error that merely contains the refusal keeps the model's banner, and the
  shipped screenshot of the resting states exists. The three supervisor legs run their Rust
  tests; the five UI legs pin the assertions inside each named test block of the shipping
  e2e specs — they check that the specs still carry the assertions, not that a browser ran
  them — and the screenshot leg checks the committed image exists.
- **Target:** 9

## Command

The script is the source of truth; this file records its output as a frozen snapshot at the
commit that adds it.

```bash
bash scripts/northstar/bring-the-brain-back.sh
```

## Output

```text
9
```

Exit status `0`, re-run on the `feat/bring-the-brain-back` tree (stage plus this change).

## Verdict

PASS — measured `9` against target `9` on 2026-12-16.

The repository gate on the same tree:

```text
126 passed, 10 warnings in 22.05s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 346 passed
GATE: PASS
```
