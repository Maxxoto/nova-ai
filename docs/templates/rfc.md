<!-- Copy this file to docs/rfc/RFC-<NNNN>-<slug>.md. The number is the highest existing
     number plus one. Never reuse a number and never renumber after review starts. -->

# RFC-<NNNN> — <the decision in one line>

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-<NNNN>](RFC-<NNNN>-<slug>.md) (<its title>)
- **Relates to:** [RFC-<NNNN>](RFC-<NNNN>-<slug>.md) (amends §N) · [RFC-<NNNN>](RFC-<NNNN>-<slug>.md) (unaffected)
- **Covers (PRD):** [`docs/prd/<slug>.md`](../prd/<slug>.md)
- **Measured on:** <OS and version>, <hardware>, <build profile>
- **Milestone:** <M<n>, or "post-M<n>, an improvement to a shipped feature">

---

## 1. Summary

State the decision in one paragraph, then show the evidence that no one has made it yet.
Quote the log line, the `file:line`, or the command and its output.

If you cannot quote something, you have a preference. Go measure it first.

## 2. Motivation

What changed since this was last settled, and what the current state costs. One bullet per
cost. Each bullet names who pays it: a user waiting, a battery draining, a reviewer guessing,
a build that fails on another machine.

## 3. Scope

### In

1. One numbered item per deliverable this RFC commits to.
2. Keep the list short enough to check off.

### Out

- What this RFC deliberately does not decide, and the reason. An `Out` item with no reason
  becomes next month's argument.

## 4. Detailed Design

### 4.1 What the system does today

The current path, with a citation per claim. Point at the build flag, the config line, the
call site. A reader must be able to check you in one grep.

### 4.2 The decision

One sentence. Then the options that lost:

| Option | Cost | Why rejected |
| --- | --- | --- |
| <alternative> | <what it would take> | <the specific reason> |

Write the rejected reason so a later run does not relitigate it. "Too complex" is not a
reason. "Adds 40 MB to the bundle, and the envelope in RFC-0004 §4.7 is 150 MB" is.

### 4.3 Measurement protocol

What you measure, on which machine, how many runs, and the number that decides it. Name the
fixture and the command.

An RFC that claims a speedup without this section is a proposal, not a decision.

### 4.4 Packaging

What ships: the crate feature, the vendored library, the binary, the artifact size. State
what the build must carry that it does not carry today.

### 4.5 Rollback

The flag, the config value, or the command that returns the system to §4.1. Write the
rollback before you write the design. If rollback is manual and undocumented, say so.

## 5. Interfaces and data structures

Every type, flag, environment variable, log line, or CLI surface this adds or changes. One
line each. A reviewer should be able to grep every name in this section.

## 6. Risks and failure modes

| Risk | How it shows up | Mitigation |
| --- | --- | --- |
| <risk> | <the symptom a user or log shows> | <what catches it> |

The failure a reviewer will ask about first goes at the top of the table.

## 7. Open questions

1. <question> — <who answers it, and by when>

An open question that blocks the design keeps this RFC at `Draft`. Do not mark it `Accepted`
with a blocking question still open.

## 8. Dependencies

| Dependency | Kind | Version or pin | Why |
| --- | --- | --- | --- |
| <name> | crate · system library · external service · RFC | <pin> | <what it provides> |

## 9. Acceptance mapping

| RFC section | Decision | PRD requirement | Gate |
| --- | --- | --- | --- |
| §4.2 | <the decision> | `R<n>` | `<command>` → <expected output> |

Every row maps to a requirement with a runnable gate. A row with no requirement is a decision
no one will execute, so delete the row or write the requirement.

## 10. Milestone alignment

Which milestone this lands in, what it unblocks, and the order against the other work in that
milestone.

## 11. Changelog

- <YYYY-MM-DD> — RFC written.

Append one line per edit. Never rewrite an accepted RFC to say something new. Write a new RFC,
set this one to `Status: Superseded`, and link the replacement.

---

## The bar this document has to clear

- Every claim about today's behaviour carries a `file:line` or a command and its output.
- Every claimed improvement has a measurement in §4.3, on named hardware.
- Every decision has a rollback in §4.5.
- Every decision with a product effect has a PRD requirement in §9.
- A build-time or packaging decision needs all of the above. That is the class of decision
  nobody notices until a release is broken.
- The check agrees before the RFC is published:
  `python3 ~/.orca/automations/nova-ai-loop/features.py rfc-check docs/rfc/RFC-<NNNN>-<slug>.md`
  prints `is a decision document` only when the header, the eleven sections, the `In`/`Out`
  scope, the rollback and the summary's citation are all there.
