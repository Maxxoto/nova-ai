# PRDs

One feature per file, named for the feature: `docs/prd/<feature>.md`. The file *is* the
work item — `scripts/autonomy/features.py` reads it and decides what the automation does
next. New PRDs start from [`docs/templates/prd.md`](../templates/prd.md).

## What the loop reads

The frontmatter, then the checkbox lines.

```markdown
---
feature: restore-memory-port
branch: feat/restore-memory-port
base: stage
order: 10
depends: []
---
```

| Key | Default | Meaning |
| --- | --- | --- |
| `feature` | the filename | Feature slug used in evidence paths |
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
checked and no pull request is **publish** — the loop opens the PR. A feature with an open
or merged PR is skipped, so one feature is developed at a time and finishable work gets
published before new work starts.

## Rules a PRD must satisfy

- Every requirement has a `Gate:` line with a command and an expected result. If you
  cannot write the command, the requirement is not ready.
- Every requirement cites the problem it removes (`Serves:`).
- The problem quotes evidence — a `file:line`, a command and its output, or a document
  line. A problem nobody has observed is an assumption, and it says so.
- No version numbers. Use `### History` bullets.
- One feature per document. If the solution needs "and also", split the file.

## Adding work

Write the PRD on a branch, open a PR to `stage`, merge it. The loop reads `docs/prd/`
from `origin/stage`, so a PRD that is not merged is not work yet — that is deliberate:
the integration branch is the only backlog.
