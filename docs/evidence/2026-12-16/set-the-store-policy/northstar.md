# Northstar — set-the-store-policy

- **Requirement:** northstar job — the built feature had no complete `## Northstar` metric.
- **Metric:** Count of the feature's six shipped outcomes that hold: the `Local store` row states the cap beside the bytes (default and saved); a valid cap saves through `set_settings` unrounded with the rest of the profile intact; values `normalize` rewrites or the store cannot hold are refused without writing; picking a `Keep captures` window persists it (`Forever` as `null`); stored out-of-list and zero windows render as stored without being newly offered; and the committed Privacy screenshot exists and the PRD embeds it.
- **Target:** 6

## Command

Run from the repository root:

```bash
bash scripts/northstar/set-the-store-policy.sh
```

## Output

```text
6
```

Exit status `0`.

## Verdict

PASS — measured `6` against target `6` on 2026-12-16.

The repository gate on the same tree:

```text
126 passed, 10 warnings in 23.24s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 346 passed
GATE: PASS
```
