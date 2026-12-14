---
feature: <feature-slug>
branch: feat/<feature-slug>
base: stage
rfc: docs/rfc/RFC-<NNNN>-<slug>.md
surface: <shell|ui|sidecar|harness>
visual: <true|false>
order: 10
depends: []
---

# <Feature name>

- **Owner:** Maxxoto
- **Status:** Ready
- **Refs:** <file:line · RFC section · README line this comes from>

## 1. Problem

What is wrong today, with the evidence that proves it: a `file:line`, a command and its
output, or a quoted document line. State the cost in something a person feels — a wrong
answer, a lost conversation, a broken build, a support question.

No solution words in this section.

## 2. Solution

One paragraph. Then the alternatives that were rejected and why, so a later run does not
relitigate a decision it cannot see.

| Rejected | Reason |
| --- | --- |
| <alternative> | <reason> |

## Northstar

The one number that says this feature is usable and worth having. A feature without one is
a set of ticked boxes, not a result. The PRD's author — the person filing a hand proposal
or the loop writing one — drafts this section with the proposal; the loop's `northstar`
job backfills only built PRDs written before the rule, and its `measure` job measures and
refines the feature until the number reaches its target.

- **Metric:** <the number, and what it counts>
- **Command:** `<a command that prints it on this Mac>` → one number on stdout, exit 0
- **Target:** <the value that makes the feature worth having>
- **Last measured:** <value> — <YYYY-MM-DD>, or `not yet measured` for a proposal whose
  feature does not exist yet (use a baseline measurement of the current system when one is
  available)

The command is the proof: it runs on this Mac, uses what the feature already has, and prints
one number. For a proposal whose feature is not built yet, name the command that will print
the number once it exists; when not even a baseline can run before the build, write
`not yet measured` and the loop's first `measure` run records the value. Raising the target
is the owner's decision; a run never moves it to meet a measurement it failed to move.

## 3. Requirements

Each requirement is one independently verifiable unit. The checkbox form is what the loop
reads: `- [ ] R<n> — ...` for open work, `- [x] R<n> — ...` for done, and
`- [ ] R<n> — ... (blocked: why)` when a human must act first.

A requirement without a runnable `Gate:` line is not ready. The gate is a command and its
expected result, not a sentence.

- [ ] R1 — When <trigger or state>, the <system> shall <observable response>.
  - Serves: <the problem sentence it removes>
  - Gate: `<command>` → <expected output>
- [ ] R2 — ...

### Baseline gate

Every requirement also satisfies the repository gate: `bash ~/.orca/automations/nova-ai-loop/gate.sh`
prints `GATE: PASS` (the same commands are in `AGENTS.md` §4, runnable without the harness). A requirement that touches a surface the baseline gate does not
cover (Rust, the UI, packaging) names its own build command above as well.

## 4. Visual

The image that shows the change, and the requirement that proves it exists. Delete this
section and set `visual: false` only when nothing the user sees moves — a refactor that keeps
the pixels identical. A `surface: ui` PRD is visual already, so it keeps this section unless
it says `visual: false`.

```markdown
- [ ] R<n> — The PRD shall show <the state this PRD adds>.
  - Serves: a review of a visual change nobody can see
  - Gate: `test -s docs/evidence/<YYYY-MM-DD>/<slug>/ui-<surface>.png` → exit 0

## Visual

![<what the image shows>](docs/evidence/<YYYY-MM-DD>/<slug>/ui-<surface>.png)
```

The image is the shipping UI after the change — captured with
`node shell/ui/scripts/capture-design-screens.mjs` for a `shell/ui` change, or a screenshot
of the running window for a shell behaviour change. A mockup belongs in `docs/design-screens`
while this is still a proposal; the evidence image replaces it once the change lands. See
*Visual evidence* in `~/.orca/automations/nova-ai-loop/LOOP.md`.

## 5. Out of scope

What this PRD deliberately does not do, one line each.

## 6. History

- <YYYY-MM-DD> — PRD written.
