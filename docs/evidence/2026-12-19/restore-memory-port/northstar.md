# Northstar — restore-memory-port

- **Requirement:** measure job — the northstar was due a measurement (4 days since 2026-12-15).
- **Metric:** Count of the feature's five guarantees that hold: the port resolves from the domain ports package, the adapter imports, a cleared thread reads back empty, other threads stay intact, and clearing twice succeeds
- **Target:** 5

## Command

Run from the repository root:

```bash
bash scripts/northstar/restore-memory-port.sh
```

## Output

Re-ran the command above on this branch on 2026-12-19:

```text
5
```

Re-verified on 2026-12-22 after extracting the command into the script: exit status `0` under both a plain shell (`bash scripts/northstar/restore-memory-port.sh`) and `bash -euo pipefail scripts/northstar/restore-memory-port.sh`. With a deliberately missing node id the same script printed `0` and exited `1` instead of aborting before printing a number.

## Verdict

PASS — measured `5` against target `5` on 2026-12-19.

The feature is a harness surface with no UI controls or user-visible dead paths; all five
guarantees hold and no new gap was found to fix in this run.

The repository gate on the same tree:

```text
126 passed, 10 warnings in 24.37s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 346 passed
GATE: PASS
```
