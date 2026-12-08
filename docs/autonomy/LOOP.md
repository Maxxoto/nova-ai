# nova-ai autonomous feature loop

Binding contract for the Orca automation **"nova-ai feature loop"**. One run = one
iteration = at most one requirement finished, one finished feature published, or one PRD
proposed for review. The tree ends green and committed, or the run ends with an explicit
blocker.

Every run reads [`AGENTS.md`](../../AGENTS.md) first and `docs/autonomy/LOOP.md` second.
They answer different questions: `AGENTS.md` is how a change lands here (branches, commit
shape, proof, pull request, red lines), and this file is what a run does. A run that has not
read both has not started.

The loop is backlog-driven: work exists only as a checked-in PRD under `docs/prd/`. A
run never waits for a pull request to merge — a feature under review is skipped and the
next one is worked. When no requirement is left anywhere, the run researches one gap and
**proposes** a PRD for `Maxxoto` to review; one proposal at a time.

## Schedule

| | |
| --- | --- |
| Fire | `*/5 * * * *` Asia/Jakarta — every five minutes |
| Gate | `scripts/autonomy/precheck.sh` decides whether a fire becomes a run |
| Allowed hours | **17:01–07:59 WIB** and **11:01–12:59 WIB** (OpenCode off-peak) |
| Skipped when | peak hours · a run is in flight · `docs/autonomy/STOP` exists · a PRD proposal is already open for review |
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

`publish.sh` and `publish-prd.sh` do this switch themselves and restore the account they
found, even on failure. A push goes to the repository itself, `Maxxoto/nova-ai`: `nova-ruoxi`
is a write collaborator there, so there is no fork and no cross-repository pull request.

**Why `git_for_upstream` exists:** this machine has a global
`url.git@github.com:.insteadOf https://github.com/` rewrite, and `Host github.com` uses the
work-account SSH key. A plain `git push https://github.com/Maxxoto/...` is therefore
rewritten to SSH, and GitHub refuses it (`Permission ... denied to dani-tyrads`).
`config.sh` adds a longer, identity `insteadOf` for the upstream prefix, so the URL stays
HTTPS and the `gh` credential helper answers with the active account — `nova-ruoxi`. Never
push the upstream with plain `git push`.

## Scope

The loop builds one product: the macOS desktop companion and the brain it talks to.
Every PRD names the surface it serves in `surface:`, and `features.py prd-check` refuses
a PRD that names anything else, so a fire is never spent on a front door nobody runs.

| `surface:` | Where it lives | What belongs there |
| --- | --- | --- |
| `shell` | `shell/src-tauri/src/` | the Tauri host: tray, hotkeys, capture, panel, supervisor, Rust memory store, packaging |
| `ui` | `shell/ui/src/` | the React views: panel, onboarding, settings, timeline, overlay |
| `sidecar` | `src/app/interfaces/sidecar/` | the stdio JSON-RPC server the shell spawns: ask path, streaming, tool loop, citations |
| `harness` | `src/app/{application,domain,infrastructure,adapters}/` | the agent loop, tools, skills, memory and session — what the sidecar runs on |

Out of scope, and not queued even when a PRD exists for it: the Telegram daemon
(`src/app/main.py` + `AgentLoop`), the CLI (`src/app/interfaces/cli/`), `legacy/` and the
Docs. A run that finds only out-of-scope PRDs answers `propose` and researches a desktop
gap instead. Widening the scope is an edit to `SCOPE_SURFACES` in
`scripts/autonomy/features.py` plus this table — a decision for `Maxxoto`, never a run.

## Branches and pull requests

| | |
| --- | --- |
| Feature branch | `feat/<slug>`, cut from `origin/<base>` |
| Base | `stage` — see *Why not `main`* below |
| Pull request | `Maxxoto:feat/<slug>` → `Maxxoto/nova-ai:stage` (same repository) |
| Proposal branch | `prd/<slug>`, cut from the backlog ref, never from `stage` |
| Proposal request | `Maxxoto:prd/<slug>` → `Maxxoto/nova-ai:stage`, reviewed by `Maxxoto` |
| Reviewer | `Maxxoto`, requested by `Maxxoto` — the loop authors every pull request as `nova-ruoxi` and GitHub refuses to add the author as its own reviewer, so the publish scripts switch to the reviewer account for that one call and switch back |
| Merge | Only `Maxxoto` merges; the loop never merges and never rebases history |

One feature per branch. Never commit to `stage` or `main`. Never force-push over a branch
someone else touched — the publish scripts use `--force-with-lease`, and only for this
loop's own branches.

### The backlog branch

The backlog — `docs/prd/`, `docs/templates/`, `docs/autonomy/` and `scripts/autonomy/` —
travels on its own branch, `BACKLOG_BRANCH` in `config.env` (today
`chore/autonomy-loop`), until it is merged into `stage`. A run does not wait for that
merge: `features.py backlog-ref` finds the ref that carries `docs/prd/README.md`, and a
feature branch that does not have its PRD merges that ref in before any work starts.

That is why a feature branch may contain the backlog commit. Once the backlog is on
`stage`, `backlog-ref` resolves to `origin/stage` and the carry is a no-op — nothing else
changes.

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
branch from `origin`.

A dependency does not have to be merged: if its branch exists on `origin` or locally, it is
carried. A feature whose dependency branch exists nowhere is **not eligible** — the
dependency is written first.

## Read before acting

1. `AGENTS.md` — the commit, proof and pull-request conventions every run must satisfy,
   plus the red lines. Read it before the first command.
2. `docs/prd/README.md` — the PRD contract the loop parses.
3. `docs/prd/*.md` — the backlog. Never edit a PRD's scope, only tick boxes and append
   history.
4. `docs/templates/prd.md` — the shape a proposed PRD must have.
5. The code the selected requirement touches.

## Procedure

1. **Lock.** `bash scripts/autonomy/lock.sh acquire`. If it fails, another run is in
   flight: stop immediately, touch nothing. Release it as the last act, including when the
   run stops early. A lock older than 60 minutes is stolen automatically.

2. **Baseline.** `git status --porcelain`. If a previous run left uncommitted work, finish
   and commit that first — never discard it. Then `bash scripts/autonomy/gate.sh`; if the
   baseline is red, fixing it is this run's only job.

3. **Select.** `python3 scripts/autonomy/features.py next`. It prints one of four jobs:
   `work` (open requirements), `publish` (finished, no pull request yet), `propose`
   (nothing left to build), or `idle`. Exit code 1 is `idle` — a proposal is already
   waiting for review, or the backlog is unreachable: release the lock and stop. The
   queue never waits for a pull request to merge; a feature under review is skipped.

4. **Branch.** `bash scripts/autonomy/start-feature.sh <slug>`. It cuts or resumes
   `feat/<slug>`, carries the backlog when the base does not have it, syncs the base, and
   carries dependencies. Exit 4 or 5 means a dependency or the backlog cannot be carried:
   write it to `docs/autonomy/NEEDS-INPUT.md` and stop.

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

9. **Commit.** `feat(<area>): <what changed>`, body lines `Req: R<n>`,
   `Gate: bash scripts/autonomy/gate.sh (PASS)` and `Owner: Maxxoto`. Commit only the files
   this requirement touched. The full message shape — scope, problem-first body, no counts
   from memory — is `AGENTS.md` §2.

10. **Publish, when the feature is finished.** When no open box remains,
    `bash scripts/autonomy/publish.sh <slug>` pushes the branch to `Maxxoto/nova-ai` and
    opens the pull request to `stage` with `Maxxoto` as reviewer. It is idempotent: an
    existing PR is reported, not duplicated.

11. **Propose, when the job is `propose`.** Nothing in the backlog has an open
    requirement, so the run adds work instead of idling:

    1. `bash scripts/autonomy/start-prd.sh <slug>` cuts `prd/<slug>` from the backlog ref.
    2. Research: read the code, the RFCs in `docs/rfc/`, and `docs/ARCHITECTURE_SUMMARY.md`
       for a real gap with written evidence — a `file:line`, a command and its output, a
       document line. A gap nobody has observed is not a PRD. The gap must be on one of
       the in-scope surfaces (`shell`, `ui`, `sidecar`, `harness`); another front door
       answers `propose` again rather than becoming work.
    3. Write `docs/prd/<slug>.md` from `docs/templates/prd.md`, with `surface:` naming the
       surface it serves. Every requirement names a runnable `Gate:` command and the
       problem it `Serves:`. No version numbers.
    4. `python3 scripts/autonomy/features.py prd-check docs/prd/<slug>.md` must print
       `is queueable`; a proposal the loop cannot parse is not reviewable.
    5. `bash scripts/autonomy/publish-prd.sh <slug>` pushes the branch and opens the PR to
       `stage` with `Maxxoto` as reviewer. Nothing is implemented: the PRD waits for
       review, and a merge queues the requirements.

    One proposal at a time. While it is open, `next` answers `idle` and fires skip.

12. **Report.** Five lines: requirement, files, gate result, commit hash, next requirement.

13. **Release.** `bash scripts/autonomy/lock.sh release`.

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
| Every requirement is checked and has a pull request | the job becomes `propose`; the run researches instead of idling |
| Every requirement is checked or blocked and a proposal PR is open | precheck exits non-zero, runs skip until the proposal is reviewed |
| Only `(blocked)` requirements remain | precheck exits non-zero, runs skip until unblocked |
| `docs/autonomy/STOP` exists | every scheduled run skips |
| Another run holds `docs/autonomy/.lock` | this run stops at once, touches nothing |
| Outside the off-peak windows | precheck exits non-zero, no agent starts |
| Gate red after an honest attempt | leave the branch as it is, write the failure into `NEEDS-INPUT.md` |
| A dependency branch exists nowhere | the dependent feature is skipped, never force-carried |

## Never

- Never commit to `stage` or `main`; never merge a pull request.
- Never push or open a pull request as any account other than `nova-ruoxi`.
- Never invent a requirement, or an acceptance criterion, inside a PRD that already exists.
  A PRD that does not exist yet may be proposed — that is the `propose` job, and it is
  reviewed before a single line of it is implemented.
- Never implement a requirement from a PRD that is still an open proposal.
- Never weaken a PRD's gate to make a box tickable.
- Never add a dependency, call a paid service, or create an account.
- Never edit `.env`, delete captures, or change deployment configuration.
- Never claim a pass without the gate output captured in evidence.
- Never use a work (`@tyrads.com`) account, tool, or cloud profile for this project.
