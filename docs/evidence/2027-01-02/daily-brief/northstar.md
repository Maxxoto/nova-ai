# Northstar — daily-brief

- **Requirement:** `measure` job — review follow-up on the retirement guard (last recorded 2026-12-30).
- **Metric:** Count of the retired brief's three surfaces confirmed absent from the shipping app: the Rust brief module and its tray line and card window, the React brief card and capture view, and the sidecar `session.brief` method
- **Target:** 3

## Command

Run from the repository root:

```bash
bash scripts/verify-northstar-daily-brief.sh
```

## Output

```text
3
```

Exit status `0`.

## Verdict

PASS — measured `3` against target `3` on 2027-01-02.

## Refinement check (user-visible path)

The feature is retired, so there is no brief control, window or tray item in the shipping
app to audit. The remaining `brief` matches in `shell/` and `shell/ui/src/` belong to the
separate research-assistant result brief (`research-assistant`), not to the retired daily
brief; no `daily-brief`/`DailyBrief`/`BriefCard`/`session.brief` label or method remains.
Nothing to fix test-first; the metric confirms all three removed surfaces stay absent.

## Gate

```text
$ bash ~/.orca/automations/nova-ai-loop/gate.sh
179 passed, 10 warnings in 27.35s
ALL CHECKS PASSED
rust: 461 passed
GATE: PASS
```
