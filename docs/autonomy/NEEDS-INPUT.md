# Needs input

Questions the autonomy loop cannot answer alone. One dated section per question, with the
command or file involved and exactly what the owner must provide. A requirement that waits
on an answer is marked `(blocked: reason)` in its PRD.

## 2026-12-08 — signing needs an Apple Developer ID

`docs/prd/sign-and-notarize-builds.md` is blocked on credentials only the owner can buy or
issue:

- an Apple Developer Program membership, and the **Developer ID Application** certificate
  and team id exported for `codesign`;
- a `notarytool` credential set (Apple ID, team id, app-specific password).

No code change can substitute for either.

## 2026-12-08 — no feature can be cut from `stage` until the backlog PR merges

`bash scripts/autonomy/start-feature.sh restore-memory-port` exits 6 and no run can reach a
requirement:

```
start-feature: cutting feat/restore-memory-port from origin/stage
Switched to a new branch 'feat/restore-memory-port'
start-feature: docs/prd/restore-memory-port.md is not on feat/restore-memory-port - merge the backlog PR into stage first
```

`origin/stage` carries nothing the loop needs — not the backlog, not the contract, not the
scripts:

```
$ git ls-tree -r --name-only origin/stage | grep -E 'docs/prd|scripts/autonomy|docs/autonomy' | wc -l
       0
```

`docs/prd/`, `docs/autonomy/` and `scripts/autonomy/` exist only on `chore/autonomy-loop`,
which is open as **PR #8** (`chore(autonomy): scheduled feature loop with per-feature
branches and PRs to stage`) — `mergeable: MERGEABLE`, `mergeStateStatus: CLEAN`, review
requested from `Maxxoto`, no review yet.

**Ask:** merge PR #8 into `stage`.

The loop never merges a pull request, so it cannot clear this itself, and the blocker is not
a requirement: marking requirements `(blocked: …)` would outlive the merge and strand them.
Per `docs/autonomy/LOOP.md` a feature whose base does not carry it is skipped, not
force-carried, so the run records the blocker here and stops. Nothing else needs to change:
the next run cuts from a `stage` that carries the PRD and starts at R1 of
`docs/prd/restore-memory-port.md`.

**Resolved 2026-12-08** — waiting for that merge is no longer a precondition. The loop
carries the backlog branch itself (`BACKLOG_BRANCH` in `docs/autonomy/config.env`) and
proposes its own PRDs, so a run starts as soon as a ref carries `docs/prd/`. See the
*backlog branch* and *propose* sections of `docs/autonomy/LOOP.md`.
