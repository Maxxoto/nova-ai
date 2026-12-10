# AGENTS.md

Instructions for an agent working in this repo. Adapted from the `ruo-harness` contract so
both repos commit and open pull requests the same way.

For anything the autonomy loop does — one run, one requirement, branches, evidence, PRDs —
`~/.orca/automations/nova-ai-loop/LOOP.md` is the binding contract and this file does not
override it. The harness is Orca configuration, not project code: the checkout carries the
app, `docs/prd/`, `docs/evidence/`, this file and the PR template — nothing that runs the loop. This file governs hand work and the shape of what gets committed and
reviewed. Where the two disagree about the loop, `LOOP.md` wins and this file is fixed in the
same PR.

The one rule that explains the rest: **a change is not done because the code runs, it is done
because a command proved it.** Every section below exists to keep that provable.

## 1. Land on `stage`, never on `main`

```bash
git fetch origin
git switch -c chore/<name> origin/stage   # or feat/, fix/, docs/, prd/
```

`stage` is the integration branch: features merge there, and it is the base every feature
branch is cut from (`FEATURE_BASE` in `~/.orca/automations/nova-ai-loop/config.env`). `main` is the release
line and sits far behind `stage`; it moves only by a `stage → main` pull request after the
change has lived on `stage` and been exercised. Never commit on `stage` or `main`; if you are
on either, stop and branch.

| Prefix | Use |
| --- | --- |
| `feat/` | a capability from a PRD |
| `fix/` | a defect, with the reproduction that proves it |
| `docs/` | documents only |
| `chore/` | tooling, dependencies, the autonomy loop itself |
| `prd/` | a proposed PRD awaiting review — nothing implemented on it |

A merged branch is never reused. The loop cuts and reuses its own `feat/<slug>` and
`prd/<slug>` branches; do not touch them by hand while a run holds the lock
(`~/.orca/automations/nova-ai-loop/.lock`).

## 2. Commit message

Conventional Commits, a required scope, and the repo's trailers. One logical change per
commit.

```
type(scope): imperative subject, lowercase, no full stop

The problem this removes, in two or three sentences: what broke, what it cost,
where it was found. Not a file list.

- path/or/thing: the change, where the reason is not obvious
- tests/unit/test_thing.py: the assertion that fails without this commit

Req: R2
Gate: bash ~/.orca/automations/nova-ai-loop/gate.sh (PASS)
Owner: Maxxoto
```

| Part | Rule |
| --- | --- |
| type | `feat` `fix` `docs` `test` `chore` `refactor` `perf` `build` `ci` `revert` |
| scope | required, lowercase kebab: `sidecar`, `autonomy`, `memory`, `shell`, `ui` |
| subject | under 72 characters, imperative, lowercase after the colon, no full stop |
| body | the problem, then the mechanism, then the proof |
| proof | `Req: R<n>` + `Gate: <command> (<result>)` for a PRD requirement; `Proof:` + the commands and their counts for hand work |
| trailer | `Owner: Maxxoto` — on every commit, no exceptions |
| author | `Maxxoto <ahmatdanis24@gmail.com>` — author and committer, on every commit |

Never write `wip`, `update stuff`, `fixes`, or a subject that lists files. If you cannot say
in two sentences which problem the commit removes, the change is not one commit yet.

The commit and its pull request carry the **same** identity: `Maxxoto`, never the work
account and never the reviewer. They come from different tools — `gh` sets the pull request's
author and `git` sets the commit's — so a commit made without saying who made it lands under
whatever `user.name` the checkout carries, which puts a stray author under a `Maxxoto` pull
request. Check before the first commit, and read it back after:

```bash
git config user.name                 # Maxxoto
git config user.email                # ahmatdanis24@gmail.com
git log -1 --format='%an <%ae>'      # Maxxoto <ahmatdanis24@gmail.com>
```

The wrong author is fixed with `git commit --amend --reset-author` **before** the commit is
pushed. A commit already merged into `stage` is reported in the pull request, never rewritten:
re-authoring it would rewrite shared history.

## 3. Pull request

The PR title is the commit subject, with no PR number — GitHub appends `(#n)`.

```bash
git-as Maxxoto push https://github.com/Maxxoto/nova-ai.git HEAD:refs/heads/<branch>
gh-personal pr create --repo Maxxoto/nova-ai --base stage --head <branch> \
  --title "<commit subject>" --body-file <body> --reviewer nova-ruoxi
```

- **Author:** `Maxxoto`, always — never the work account, never the reviewer, and on the
  commit as well as the pull request (§2). It owns the repository, so branches are pushed to
  it; there is no fork and no cross-repository pull request. Use
  `~/.orca/automations/nova-ai-loop/publish.sh` / `publish-prd.sh` when the change came from
  the loop, and `~/.orca/automations/nova-ai-loop/gh-account.sh` to switch back after.
- **Reviewer:** `nova-ruoxi`, always. GitHub refuses to add the author as its own reviewer, so
  the request goes to the other account; it has write access and is the identity the automated
  review already uses.
- **Merging:** the owner merges, with one bounded exception. A pull request whose review
  decision is `APPROVED`, whose base is `stage`, which is not a draft, which GitHub reports as
  `MERGEABLE` and `CLEAN`, and which carries no unanswered comment, is merged by the PR-attend
  automation below with `gh-personal pr merge <n> --squash`. Nothing else merges: not a `main`
  base, not a pull request with an open finding, not a merge GitHub has not computed yet, and
  not the feature loop, which never merges at all. An approval on `stage` is the owner's own
  cue, so the automation acts on that cue instead of waiting for a click.

### The identities, and the tools that carry them

This Mac has three GitHub accounts. Never switch the global `gh` account by hand and never
switch it back — a switch is global state that another session moves underneath you. One
command carries the identity it needs:

| Command | Account | Use it for |
| --- | --- | --- |
| `gh` | whatever `gh auth switch` last selected — on this Mac, the employer account | nothing in this repository |
| `gh-personal …` | `Maxxoto` | the pull request, its body, its review request and repo settings |
| `gh-ruoxi …` | `nova-ruoxi` | reading and writing a review as the reviewer |
| `git-as <account> …` | that account, over HTTPS | `git-as Maxxoto push …` |

The four are scripts in `~/.local/bin/` (`gh-as`, `gh-personal`, `gh-ruoxi`, `git-as`), on
`PATH`, so they work in `bash -c` and in an automation's non-interactive shell as well as in an
interactive zsh. A shell function in `~/.zshrc` does not reach those shells, which is why they
are scripts.

Two facts that make the scripts necessary on this machine:

- A global `url.git@github.com:.insteadOf https://github.com/` rewrite turns an HTTPS URL into
  SSH, so the SSH key picks the identity and no token is read. `git-as` pins the owner's HTTPS
  prefix with an identity mapping, which wins over the rewrite by prefix length.
- `git` **appends** credential helpers, so `osxkeychain` answers first with whichever account it
  stored last. `git-as` clears the list (`-c credential.helper=`) before adding its own.

The commit's author is not any of these: it is `git config user.name` (§2), which is
`Maxxoto` in this checkout. `gh` and `git-as` decide who talks to GitHub; the commit decides
who wrote the change.
- **Review automation:** a separate Orca automation ("nova-ai PR review") reviews the open
  pull requests. Its front door is `~/.orca/automations/nova-ai-loop/pr-review.sh`, its
  contract is `REVIEW.md` next to it, and the work list and brief come from that script —
  never a hand-picked pull request. It reads and writes as `nova-ruoxi` through a per-call
  `GH_TOKEN` (never `gh auth switch` — the feature loop switches the same global account),
  and it has no write path: no push, no merge, no branch edit, and neither automation
  approves its own work.
- **PR-attend automation:** a third Orca automation ("nova-ai PR attend") works the author's
  side of the review loop: it answers what a reviewer asked, fixes what is broken, and merges
  what the rule above allows. It is scheduled every minute, and `attend-precheck.sh` backs the
  next check off 1 → 5 → 15 → 30 → 60 minutes while nothing moves, so an idle repository costs
  a shell script and no agent run. Its front door is
  `~/.orca/automations/nova-ai-loop/pr-attend.sh`, its contract is `ATTEND.md` next to it, and
  it speaks as `Maxxoto` through `gh-personal` (never `gh auth switch`). It answers a question
  with a comment rather than a commit, never answers a pull request whose newest word is its
  own, and never weakens a gate to make a branch pushable.
- **Body:** [`.github/pull_request_template.md`](.github/pull_request_template.md), section
  for section, with real output pasted under `## Proof`.

## 4. Gates

Run these on the branch before pushing, and paste the real output — not a memory of it.

| Gate | Command | Expected |
| --- | --- | --- |
| Repository | `bash ~/.orca/automations/nova-ai-loop/gate.sh` | `GATE: PASS` |
| Same, without the harness | `uv run pytest -q` · `uv run python -c "import app.interfaces.sidecar"` · `python3 scripts/verify_design_md.py` · `cd shell/src-tauri && cargo test --lib` | pytest count, no output, `ALL CHECKS PASSED`, `rust: <n> passed` |
| Requirement | the PRD's own `Gate:` line | the stated result, e.g. `1 passed` |
| PRD shape | `python3 ~/.orca/automations/nova-ai-loop/features.py prd-check docs/prd/<slug>.md` | `is queueable` |
| RFC shape | `python3 ~/.orca/automations/nova-ai-loop/features.py rfc-check docs/rfc/<file>.md` | `is a decision document` |
| Document links | `python3 scripts/verify_docs.py` (also `uv run pytest -q`, `tests/unit/test_verify_docs.py`) | `RFC LINKS OK` |
| Evidence | `docs/evidence/<date>/<slug>/<R-id>.md` exists for every ticked box | present, with the command and its output |

A requirement is never ticked on a red gate, and a gate is never weakened to go green. If the
gate itself is wrong, that is a separate `fix/` PR naming the gate and why.

## 5. Red lines

- Do not weaken a gate to make it pass — no skipped test, no loosened assertion, no raised
  budget, no deleted check.
- Do not tick a PRD box without its evidence file, and do not write evidence for a command
  you did not run.
- Do not edit a merged PRD's scope; tick boxes and append to `### History` only.
- No version numbering anywhere in a PRD — filename, title, status or changelog. `### History`
  carries the story. New PRDs start from `docs/templates/prd.md`.
- Never commit `.venv/`, `node_modules/`, `target/`, a credential, a token or a capture. The
  LLM key lives in settings or the environment, never in the tree.
- Never force-push a shared branch, never rebase `stage` or `main`, never rewrite history
  another agent runs on. `--force-with-lease` is only for the loop's own branches.
- Do not name the employer's GitHub account, its login or its email in this tree or in a
  commit message. The contract names the role a command plays; which login this Mac
  happens to have selected is machine state, not repository content.
- Do not push as any account other than `Maxxoto`, never approve a pull request you authored,
  and never commit on `stage` or `main`.
- Do not touch `~/.orca/automations/nova-ai-loop/STOP`, the lock, or a run's branch while a run is in flight.

## 6. Definition of done

A task is finished when every line is true, and the report names the command that proved it:

- [ ] The change is on a `feat/` `fix/` `docs/` `chore/` or `prd/` branch cut from `origin/stage`
- [ ] `bash ~/.orca/automations/nova-ai-loop/gate.sh` printed `GATE: PASS` on this branch, and the output is pasted
- [ ] New behaviour has a test that fails without the change (red, then green)
- [ ] Every ticked PRD box has its `docs/evidence/...` file
- [ ] Every PRD names its RFC in `rfc:`, and that RFC exists and passes `rfc-check`
- [ ] The commit carries the problem, the proof and `Owner: Maxxoto`
- [ ] The PR body names what this does not do and which rules got weaker
- [ ] The commit is authored `Maxxoto`, the PR is authored as `Maxxoto`, and review is requested from `nova-ruoxi`

## 7. History

- 2026-12-08 — adopted from `ruo-harness`'s contract so both repos use the same commit and
  pull-request conventions; adapted to `stage` as the integration branch, the loop's
  `Req:`/`Gate:` trailers, and the same-repository PR flow.
- 2026-12-10 — the identity flipped: `Maxxoto` authors every commit and pull request, and
  `nova-ruoxi` reviews. The automated review runs as `nova-ruoxi`, and GitHub will not let an
  account review its own work, so the author had to become the owner and the reviewer the
  automation's account.
- 2026-12-10 — the merge rule gained one exception: an approved pull request on `stage` merges
  itself through the PR-attend automation. The owner set it, and it is bounded by the five
  conditions in §3 rather than by trust in the agent. In its first passes the automation merged
  `#80` and `#83` on its own, and it refused to lower a condition while GitHub answered HTTP 500
  to its merge attempts.
