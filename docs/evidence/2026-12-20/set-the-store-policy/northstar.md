# Northstar — set-the-store-policy

- **Requirement:** measure job — the feature's northstar was due a measurement (last measured 2026-12-16).
- **Metric:** Count of the feature's six shipped outcomes that hold: the `Local store` row states the cap beside the bytes (default and saved); a valid cap saves through `set_settings` unrounded with the rest of the profile intact; values `normalize` rewrites or the store cannot hold are refused without writing; picking a `Keep captures` window persists it (`Forever` as `null`); stored out-of-list and zero windows render as stored without being newly offered; and the committed Privacy screenshot exists and the PRD embeds it.
- **Target:** 6
- **Measured:** 6 — 2026-12-20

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

The Local store row's `Save cap` and `Keep captures` controls went through the
optimistic `setField`, which swallowed a rejected `set_settings` write. A
refused write therefore left the row showing a cap or window the store never
received until the next load.

- Test first: `shell/ui/e2e/store-policy.spec.ts` — `rolls back the cap and window when the shell refuses the write`.
  - Before the change: `pnpm --dir shell/ui exec playwright test e2e/store-policy.spec.ts -g "rolls back the cap and window"` → `1 failed` (no refusal alert, row kept the unsaved value).
  - After the change: same command → `1 passed`.
- Fix: `SettingsWindow.tsx` persists the store policy through `commitStorePolicy`, which restores the previous profile and shows the shell's reason in the row when the write rejects.

## Verdict

PASS — measured `6` against target `6` on 2026-12-20.

The repository gate on the same tree:

```text
132 passed, 10 warnings in 21.97s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 356 passed
GATE: PASS
```
