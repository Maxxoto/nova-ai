# Northstar — set-the-store-policy

- **Requirement:** measure job — the feature's northstar was due a measurement (last measured 2026-12-20).
- **Metric:** Count of the feature's six shipped outcomes that hold: the `Local store` row states the cap beside the bytes (default and saved); a valid cap saves through `set_settings` unrounded with the rest of the profile intact; values `normalize` rewrites or the store cannot hold are refused without writing; picking a `Keep captures` window persists it (`Forever` as `null`); stored out-of-list and zero windows render as stored without being newly offered; and the committed Privacy screenshot exists and the PRD embeds it.
- **Target:** 6
- **Measured:** 6 — 2026-12-23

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

## Improvement (audit while at target)

The Local store row rolled a refused `set_settings` write back to the profile
captured when that write started. When a second pick was made before the first
write settled and both were refused, the second refusal restored the first
refused pick (for example `7 days`) even though the shell still held `Forever`
— the row claimed a retention window the store never received.

- Test first: `shell/ui/e2e/store-policy.spec.ts` — `keeps the saved policy when overlapping writes are refused`.
  - Before the change: `pnpm --dir shell/ui exec playwright test e2e/store-policy.spec.ts -g "keeps the saved policy when overlapping writes are refused"` → `1 failed` (expected `forever`, received `7`).
  - After the change: same command → `1 passed`.
- Fix: `SettingsWindow.tsx` tracks the last policy the shell confirmed saved (`savedPolicyRef`, updated from shell-sourced profiles and successful writes). A refused write now restores only the field it tried to change and only while the row still shows that value, so a newer pick wins and an earlier refused pick is never restored as saved.

## Verdict

PASS — measured `6` against target `6` on 2026-12-23.

The repository gate on the same tree:

```text
148 passed, 10 warnings in 31.27s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 382 passed
GATE: PASS
```
