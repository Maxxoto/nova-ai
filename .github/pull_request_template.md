# What changed and why

<!-- The problem this removes, two or three sentences. Not a file list. -->

# Proof

<!-- Paste the real output, not a description of it. -->

```
$ bash ~/.orca/automations/nova-ai-loop/gate.sh
GATE: PASS
```

# What this does not do

<!-- The edges a reviewer would otherwise go hunting for. -->

# Rules that got weaker

<!-- A raised budget, an allowlist entry, a skipped test, a loosened assertion.
     Write `none` if there are none — this is the only section a reviewer argues with. -->

none

# Checklist

- [ ] Branch cut from `origin/stage`; nothing committed on `stage` or `main`
- [ ] `bash ~/.orca/automations/nova-ai-loop/gate.sh` printed `GATE: PASS` on this branch
- [ ] Every ticked PRD box has its `docs/evidence/...` file with the command and its output
- [ ] New behaviour has a test that fails without the change (red, then green)
- [ ] Commit carries the problem, the proof and `Owner: Maxxoto`
- [ ] Authored as `nova-ruoxi`; review requested from `Maxxoto`
