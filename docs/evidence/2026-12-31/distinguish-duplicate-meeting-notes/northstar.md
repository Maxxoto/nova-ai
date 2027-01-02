# Northstar — distinguish-duplicate-meeting-notes

- **Requirement:** measure job — the northstar was due a measurement (7 days since 2026-12-24).
- **Metric:** Count of the three shipped guarantees that hold: duplicate-titled sections are listed with distinct 1-based positions, reading a listed section by position returns its own heading and body, and a duplicate title-only read returns an error while unique-title and whole-day reads stay unchanged
- **Target:** 3

## Command

Run from the repository root:

```bash
bash scripts/northstar/distinguish-duplicate-meeting-notes.sh
```

## Output

Re-ran the command above on this branch on 2026-12-31:

```text
3
```

Exit status `0`.

## Audit

The feature is a shell MCP surface (`list_meeting_notes` and `get_meeting_note`) with no UI
controls to audit. Re-read `shell/src-tauri/src/mcp.rs`: `list_meeting_notes` emits a
per-day 1-based `section` from the shared non-empty `## ` heading rule; `get_meeting_note`
selects by `section`, rejects non-positive/non-integer/out-of-range positions and a
`title` that disagrees with the selected heading, and refuses a duplicated `title` without
`section` with the match count and the `section` argument; unique-title, whole-day and
existing date/path/vault refusals are unchanged. Both tool definitions advertise `section`
in their `inputSchema` and descriptions. No dead path or friction was found.

## Verdict

PASS — measured `3` against target `3` on 2026-12-31.

## Gate

```text
$ bash ~/.orca/automations/nova-ai-loop/gate.sh
181 passed, 10 warnings in 26.14s
ALL CHECKS PASSED
rust: 443 passed
GATE: PASS
```

## Gate

```text
$ bash ~/.orca/automations/nova-ai-loop/gate.sh
181 passed, 10 warnings in 26.14s
ALL CHECKS PASSED
rust: 443 passed
GATE: PASS
```
