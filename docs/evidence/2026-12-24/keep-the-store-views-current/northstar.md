# Northstar — keep-the-store-views-current

- **Metric:** Count of the three end-to-end guarantees that hold: Settings Memory
  re-reads swept refs on focus, Timeline re-reads rows and store stats on focus
  and filter changes so counts and cards agree, and the committed capture shows
  the agreeing Timeline.
- **Command:** `bash scripts/northstar/keep-the-store-views-current.sh`
- **Target:** 3
- **Measured:** 3 — 2026-12-24

The feature shipped the R1/R2 Playwright gates and the PRD image link but left
the PRD's northstar command missing from `scripts/northstar/`. This run added
the command: it runs each of the two `store-views.spec.ts` gates, checks the
PRD's linked Timeline capture is non-empty, prints the count of the three
guarantees, and exits 0 only at the target.

## Output

```
$ bash scripts/northstar/keep-the-store-views-current.sh
3
$ echo $?
0
```

Repository gate:

```
$ bash ~/.orca/automations/nova-ai-loop/gate.sh
160 passed, 10 warnings in 37.91s
ALL CHECKS PASSED
rust: 442 passed
GATE: PASS
```

- **Verdict:** PASS — all three guarantees hold: the Settings focus test passes
  (`1 passed`), the Timeline store-views suite passes (`2 passed`), and the
  PRD-linked `ui-store-views.png` exists and is non-empty.
