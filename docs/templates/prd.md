---
feature: <feature-slug>
branch: feat/<feature-slug>
base: stage
surface: <shell|ui|sidecar|harness>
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

## 4. Out of scope

What this PRD deliberately does not do, one line each.

## 5. History

- <YYYY-MM-DD> — PRD written.
