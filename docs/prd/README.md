# PRDs

One feature per file, named for the feature: `docs/prd/<feature>.md`. The file *is* the
work item — `~/.orca/automations/nova-ai-loop/features.py` reads it and decides what the automation does
next. New PRDs start from [`docs/templates/prd.md`](../templates/prd.md).

## What the loop reads

The frontmatter, then the checkbox lines.

```markdown
---
feature: restore-memory-port
branch: feat/restore-memory-port
base: stage
rfc: docs/rfc/RFC-0006-memory-system.md
surface: harness
order: 10
depends: []
---
```

| Key | Default | Meaning |
| --- | --- | --- |
| `feature` | the filename | Feature slug used in evidence paths |
| `surface` | — (required) | The desktop surface the work serves: `shell`, `ui`, `sidecar` or `harness`. A PRD naming anything else is refused by `prd-check` and never queued — see *Scope* in `~/.orca/automations/nova-ai-loop/LOOP.md` |
| `visual` | on for `surface: ui`, off otherwise | Whether the PRD has to carry an image of the change: a `## Visual` section embedding a picture under `docs/`, plus one requirement whose `Gate:` asserts that file (`test -s`). `prd-check` refuses a visual PRD without both |
| `rfc` | — (required) | The RFC that governs this PRD's technical decision, as a repository path: `docs/rfc/RFC-<NNNN>-<slug>.md`. A PRD with no RFC is a wish whose mechanism nobody wrote down, so `prd-check` refuses it and `scripts/verify_docs.py` fails the repository gate. The RFC is written from [`docs/templates/rfc.md`](../templates/rfc.md) and is asked to name this PRD back in its `Covers (PRD):` line. That back-link is a convention, not a check: the gate proves the PRD's pointer resolves, and the legacy RFCs still list F-xx features rather than PRD paths |
| `branch` | `feat/<filename>` | The branch the loop works on |
| `base` | `stage` | The branch the feature branch is cut from, and the PR target |
| `order` | `0` | Lower runs first |
| `depends` | `[]` | Other feature slugs this one needs. A dependency that is not already in `base` or `main` is merged into the feature branch before work starts |

Checkbox lines drive state:

| Line | Meaning |
| --- | --- |
| `- [ ] R1 — ...` | Open work the loop may pick up |
| `- [x] R1 — ...` | Done |
| `- [ ] R1 — ... (blocked: why)` | Waits for a human; never picked up |

A feature with open boxes and no pull request is **work**. A feature with every box
checked and no pull request is **publish** — the loop opens the PR. A feature with an
*open* PR is skipped, and the next feature is worked: **the loop never waits for a pull
request to review.**

A merged pull request normally *is* the publication, because the PR only goes up when every
box is checked. When one merged early and left boxes open, those boxes are work again: the
run finishes them on `feat/<slug>` and publishes a second pull request, because a PRD that
gained ticks after its PR landed is a change no review has seen. The harness config's
`FINISH_MERGED_PRD=off` restores the older behaviour that a merge freezes its feature.

When no box is left to work, the job is **propose** — the run researches one gap and writes
a new PRD for review. The harness config's `PROPOSE_PRD=off` turns that off instead: a lane
with nothing to build idles, and the existing backlog is finished first.

The `- **Status:**` line at the top of each PRD says where the file is, so a reader does not
have to count boxes to find out. The loop ignores it: it reads the checkboxes.

| Status | Means |
| --- | --- |
| `Proposed — awaiting review` | Written, not yet read by the owner |
| `Ready` | Reviewed; no code yet |
| `In progress — <what merged so far>` | Some requirements landed, some open |
| `Implemented (<date>) — <n>/<n> requirements ticked, merged in #<pr>` | Every requirement ticked and merged; names the PR and the evidence directory |
| `Blocked — <why>` | Waits for a human |
| `Postponed — <why>` · `Withdrawn — <why>` | Not being built, and the reason |

The status moves in the same pull request as the work, and the last tick is the one that
sets `Implemented`. A PRD still marked `Ready` with every box ticked is a stale record, not a
plan.

## Rules a PRD must satisfy

- Every PRD names the desktop surface it serves in `surface:`, and only the desktop app is
  in scope (`shell`, `ui`, `sidecar`, `harness`). A PRD for another front door — the
  Telegram daemon, the CLI, `legacy/` — is not queueable: the run proposes desktop work
  instead of spending the fire on it.
- Every requirement has a `Gate:` line with a command and an expected result. If you
  cannot write the command, the requirement is not ready.
- Every PRD names the RFC that governs its technical decision in `rfc:`, and that RFC exists.
  Write the RFC first when the decision is not recorded yet, or point at the component RFC
  that already governs the surface. When no component RFC covers the feature, the umbrella
  design ([`RFC-0001`](../rfc/RFC-0001-desktop-companion.md)) is the honest parent, and the
  gap it hides is worth a component RFC of its own. The umbrella lists the seven PRDs it
  parents in its own `Covers (PRD):` line, which doubles as the list of component RFCs still
  owed.
- Every requirement cites the problem it removes (`Serves:`).
- The problem quotes evidence — a `file:line`, a command and its output, or a document
  line. A problem nobody has observed is an assumption, and it says so.
- A PRD for a change the user can see carries an image of it. `surface: ui` is visual by
  default; another surface opts in with `visual: true`. The image is embedded in
  `## Visual` from `docs/`, and a requirement's `Gate:` asserts the file, so the change is
  shown and not described. `prd-check` refuses a visual PRD that has neither.
- Every PRD carries a `## Northstar`: one number that says the feature is usable, the
  command that prints it, the target that makes it worth having, and when it was last
  measured. A feature is finished when that number is measured and clears its target, not
  when its boxes are ticked. The loop's `prd-check` (harness-side, in
  `~/.orca/automations/nova-ai-loop/features.py`, not a script in this repository) refuses
  a new proposal without the section. That applies to new proposals now: PRDs written
  before the rule are backfilled by the loop's `northstar` job, one built feature per run.
- No version numbers. Use `### History` bullets.
- One feature per document. If the solution needs "and also", split the file.

## Adding work

Two ways, both reviewed before anything is built.

**By hand.** Write the PRD on a `prd/<slug>` branch, open a PR to `stage`. The loop reads
the PRDs from the ref that carries the backlog (`~/.orca/automations/nova-ai-loop/features.py
backlog-ref`), so a PRD is work as soon as its branch exists — a merge is not a
precondition for the loop to see it.

**By the loop.** With no open requirement left, `features.py next` answers `propose`:
the run reads the code and the RFCs, writes one PRD from the template, runs
`prd-check`, and opens it as a PR. One proposal at a time — while it waits for review,
runs skip. Nothing in a proposed PRD is implemented until its PR is merged.
