# nova-ai autonomous feature loop

Binding contract for the Orca automation **"nova-ai feature loop"**. One run = one
iteration = at most one requirement finished, or one finished feature published. The tree
ends green and committed, or the run ends with an explicit blocker.

The loop is backlog-driven: it never invents a feature. Work exists only as a checked-in
PRD under `docs/prd/`. No eligible PRD means the run skips.

## Schedule

| | |
| --- | --- |
| Fire | `*/5 * * * *` Asia/Jakarta — every five minutes |
| Gate | `scripts/autonomy/precheck.sh` decides whether a fire becomes a run |
| Allowed hours | **17:01–07:59 WIB** and **11:01–12:59 WIB** (OpenCode off-peak) |
| Skipped when | peak hours · a run is in flight · `docs/autonomy/STOP` exists · no eligible PRD |
| Stop switch | `touch docs/autonomy/STOP` (delete it to resume) |

Peak hours are the whole point of the gate: a fire outside the windows exits before any
agent starts, so the seat is never spent.

## Identity

Every branch and pull request is authored by **`nova-ruoxi`**, never by the work account
and never by `Maxxoto`:

```bash
bash scripts/autonomy/gh-account.sh use     # switches gh, prints the previous login
bash scripts/autonomy/gh-account.sh restore <login>
```

`publish.sh` does this switch itself and restores the account it found, even on failure.
A push must go to the fork `nova-ruoxi/nova-ai`, because `nova-ruoxi` has read-only access
to the upstream repository.

**Why `git_for_fork` exists:** this machine has a global
`url.git@github.com:.insteadOf https://github.com/` rewrite, and `Host github.com` uses the
work-account SSH key. A plain `git push https://github.com/nova-ruoxi/...` is therefore
rewritten to SSH, and GitHub refuses it (`Permission ... denied to dani-tyrads`).
`config.sh` adds a longer, identity `insteadOf` for the fork's prefix, so the URL stays
HTTPS and the `gh` credential helper answers with the active account. Never push the fork
with plain `git push`.

## Branches and pull requests

| | |
| --- | --- |
| Feature branch | `feat/<slug>`, cut from `origin/<base>` |
| Base | `stage` — see *Why not `main`* below |
| Pull request | `nova-ruoxi:feat/<slug>` → `Maxxoto/nova-ai:stage` |
| Reviewer | `Maxxoto`, requested by `Maxxoto` — `nova-ruoxi` has read-only access upstream and GitHub refuses a review request from it, so `publish.sh` switches to the reviewer account for that one call and switches back |
| Merge | Only `Maxxoto` merges; the loop never merges and never rebases history |

One feature per branch. Never commit to `stage` or `main`. Never force-push over a branch
someone else touched — `publish.sh` uses `--force-with-lease`, and only for this loop's
own branches.

### Why not `main`

`main` is the release line and sits far behind `stage`: it has no `shell/`, no memory
surface, none of RFC-0011. A branch cut from `main` would build against September's tree
and its commits would apply onto a different codebase. `stage` is the integration tip, and
PR history (`stage → main`, PRs #6 and #7) shows that is how this repo ships.

To switch, set `FEATURE_BASE=main` and `PR_BRANCH=main` in `docs/autonomy/config.env`
*after* promoting `stage` into `main`. Nothing else changes.

### Dependencies

`depends:` in a PRD names other feature slugs. A dependency that is not already contained
in the feature's base branch is merged into the feature branch before work starts
(`start-feature.sh`), so a feature is always developed on top of the features it needs.

With `FEATURE_BASE=stage` this is usually a no-op — a branch cut from the integration tip
already carries every feature merged into `stage`, which is the dependency rule satisfied
by construction. With `FEATURE_BASE=main` the same command actively pulls each dependency
branch from the fork.

A feature whose dependency is neither on `stage` nor in `main` is **not eligible**: the
dependency is finished and merged first.

## Read before acting

1. `docs/prd/README.md` — the PRD contract the loop parses.
2. `docs/prd/*.md` — the backlog. Never edit a PRD's scope, only tick boxes and append
   history.
3. The code the selected requirement touches.

## Procedure

1. **Lock.** `bash scripts/autonomy/lock.sh acquire`. If it fails, another run is in
   flight: stop immediately, touch nothing. Release it as the last act, including when the
   run stops early. A lock older than 60 minutes is stolen automatically.

2. **Baseline.** `git status --porcelain`. If a previous run left uncommitted work, finish
   and commit that first — never discard it. Then `bash scripts/autonomy/gate.sh`; if the
   baseline is red, fixing it is this run's only job.

3. **Select.** `python3 scripts/autonomy/features.py next`. It prints
   `{"job": "work"|"publish", ...}` for the feature this run owns. Exit code 1 means there
   is nothing to do: release the lock and stop.

4. **Branch.** `bash scripts/autonomy/start-feature.sh <slug>`. It cuts or resumes
   `feat/<slug>`, syncs the base, and carries dependencies. Exit 4 or 5 means a dependency
   cannot be carried: write it to `docs/autonomy/NEEDS-INPUT.md` and stop.

5. **Implement.** One requirement, plus a test that fails before the change and passes
   after. Deterministic tests: no `sleep`, no network, no new runtime dependency. No scope
   beyond the requirement.

6. **Gate.** `bash scripts/autonomy/gate.sh` must print `GATE: PASS`, and the
   requirement's own `Gate:` command must print what the PRD expects. A requirement is
   never ticked on a red gate.

7. **Evidence.** Write `docs/evidence/<YYYY-MM-DD>/<slug>/<R-id>.md` with the requirement
   text, the gate command, its verbatim output, and a verdict line.

8. **Tick.** Change `- [ ] R<n>` to `- [x] R<n>` and append
   `· evidence: docs/evidence/<date>/<slug>/<R-id>.md`. Append a `### History` bullet.

9. **Commit.** `feat(<area>): <what changed>`, body lines `Req: R<n>` and
   `Gate: bash scripts/autonomy/gate.sh (PASS)`. Commit only the files this requirement
   touched.

10. **Publish, when the feature is finished.** When no open box remains,
    `bash scripts/autonomy/publish.sh <slug>` pushes to the fork and opens the pull request
    to `stage` with `Maxxoto` as reviewer. It is idempotent: an existing PR is reported,
    not duplicated.

11. **Report.** Five lines: requirement, files, gate result, commit hash, next requirement.

12. **Release.** `bash scripts/autonomy/lock.sh release`.

## When a human is needed

If the run cannot proceed without a decision, credential, paid step, or account:

1. Append the exact question and the command or file involved to
   `docs/autonomy/NEEDS-INPUT.md` under a dated heading.
2. Mark that requirement `(blocked: reason)` in the PRD.
3. Continue with the next unblocked requirement in the same run if one exists; otherwise
   stop.

## Stop conditions

| Condition | Effect |
| --- | --- |
| Every requirement is checked or blocked | precheck exits non-zero, runs skip |
| Only `(blocked)` requirements remain | precheck exits non-zero, runs skip until unblocked |
| `docs/autonomy/STOP` exists | every scheduled run skips |
| Another run holds `docs/autonomy/.lock` | this run stops at once, touches nothing |
| Outside the off-peak windows | precheck exits non-zero, no agent starts |
| Gate red after an honest attempt | leave the branch as it is, write the failure into `NEEDS-INPUT.md` |
| A dependency is not merged and not on `stage` | the dependent feature is skipped, not force-carried |

## Never

- Never commit to `stage` or `main`; never merge a pull request.
- Never push or open a pull request as any account other than `nova-ruoxi`.
- Never invent a feature, a requirement, or an acceptance criterion the PRD does not state.
- Never weaken a PRD's gate to make a box tickable.
- Never add a dependency, call a paid service, or create an account.
- Never edit `.env`, delete captures, or change deployment configuration.
- Never claim a pass without the gate output captured in evidence.
- Never use a work (`@tyrads.com`) account, tool, or cloud profile for this project.
