# Northstar — local-context-mcp

- **Date:** 2026-12-24
- **Metric:** Count of the feature's five guarantees that hold.
- **Target:** 5
- **Measured:** 5

## Command

```bash
bash scripts/northstar/local-context-mcp.sh
```

## Output

```
5
```

Exit code: 0 (all five guarantees hold: initialize handshake and `tools/list`,
capture metadata filter and lookup, cited memory search, meeting note list and
read, read-only local tools and clean stdout).

## User-visible path audit

The feature has no desktop UI or Settings controls; its user-visible path is the
headless `mcp` stdio subcommand and its five read-only tools. The northstar run
exercises each of them end to end through the Rust test legs above and all five
pass, so no dead control or friction was found to fix in this measurement.
