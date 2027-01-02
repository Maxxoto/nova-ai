---
feature: distinguish-duplicate-meeting-notes
branch: feat/distinguish-duplicate-meeting-notes
base: stage
rfc: docs/rfc/RFC-0029-distinguish-duplicate-meeting-notes.md
surface: shell
visual: false
order: 280
depends: []
---

# Distinguish meeting notes that share a title

- **Owner:** Maxxoto
- **Status:** Proposed — awaiting review
- **Refs:** QA issue #288 (`get_meeting_note returns only the first duplicate "## Meeting" section`) ·
  `shell/src-tauri/src/mcp.rs:247-260` (`list_meeting_notes` entries carry no position) ·
  `shell/src-tauri/src/mcp.rs:266-289`, `:346-369` (`get_meeting_note` / `extract_section`
  stop at the first matching heading) · `shell/src-tauri/src/meeting_note.rs:34-37`
  (`DEFAULT_TITLE = "Meeting"`) · RFC-0029

## 1. Problem

A day's vault note can contain several `## Meeting` sections, one per unnamed meeting,
because the writer appends a new section under `DEFAULT_TITLE` every time
(`shell/src-tauri/src/meeting_note.rs:34-37`). The local-context MCP reader cannot
tell those sections apart or read the later ones:

- `list_meeting_notes` walks each `## ` line and returns only `{date, title, path}`
  (`shell/src-tauri/src/mcp.rs:247-260`), so duplicate headings produce identical
  entries.
- `get_meeting_note` selects a titled section with `extract_section`, which sets
  `in_section` on the first matching heading and stops at the next `## ` heading
  (`shell/src-tauri/src/mcp.rs:275-279`, `:346-369`). A title can only reach the first
  section.
- QA issue #288 reproduced it against a real vault note, `2026-12-23.md`, which has
  three `## Meeting` sections; the first is empty and the third holds the full
  transcript. Its MCP session returned three identical entries:

```json
{"date":"2026-12-23","title":"Meeting","path":".../2026-12-23.md"}
{"date":"2026-12-23","title":"Meeting","path":".../2026-12-23.md"}
{"date":"2026-12-23","title":"Meeting","path":".../2026-12-23.md"}
```

and the titled read returned only the empty heading:

```json
{"date":"2026-12-23","title":"Meeting","path":"...","markdown":"## Meeting"}
```

Only the whole-day read (`get_meeting_note({date:"2026-12-23"})`) exposed the later
two sections; no `title` value could select them. **Cost:** an external coding agent
asking for the day's meeting note receives an empty heading and cannot reach the
transcript and action items that follow, so the meeting's notes are effectively lost
to the workflow they were saved for.

## 2. Solution

Give every listed `## <title>` section a unique 1-based position within its day's
note, and let `get_meeting_note` read one section by that position. A title lookup
that matches several headings must refuse with an error naming the count and the
`section` argument instead of silently returning the first section; a unique title
and a whole-day read stay unchanged. A section is a raw line starting with `## `
whose trimmed title is non-empty, counted in document order; the reader is
line-based and does not parse Markdown fences, so a `## ` line inside a fenced
code block still counts, and both listing and reading skip blank `## ` headings by
the same rule. RFC-0029 records the mechanism, the rejected alternatives and the
rollback.

| Rejected | Reason |
| --- | --- |
| Change only the writer to produce unique default titles | Existing vault notes already contain duplicate headings, so the reported failure remains |
| Concatenate every matching section on a duplicate title | The caller still cannot tell which heading owns which body, and an empty first heading still leads the answer |
| Add a separate section-reading tool | Duplicates the existing meeting-note surface; `get_meeting_note` already owns titled-section reads |
| Select by line number | Line numbers shift with every append; position among the day's headings matches the order the list exposes |

## Northstar

- **Metric:** Count of the three shipped guarantees that hold: duplicate-titled sections are listed with distinct 1-based positions, reading a listed section by position returns its own heading and body, and a duplicate title-only read returns an error while unique-title and whole-day reads stay unchanged
- **Command:** `bash scripts/northstar/distinguish-duplicate-meeting-notes.sh` → one number on stdout, exit 0 only when the count equals the target
- **Target:** 3
- **Last measured:** 3 — 2026-12-31

## 3. Requirements

- [x] R1 — When `list_meeting_notes` lists any daily note, each entry shall carry a distinct 1-based `section` position in document order among that day's non-empty `## ` headings (blank `## ` headings skipped), while keeping `date`, `title` and `path` and still applying the requested limit to the number of listed sections as today. The gate test includes a duplicate title and a blank `## ` heading and asserts both are handled by the same counting rule as reading.
  · evidence: docs/evidence/2026-12-24/distinguish-duplicate-meeting-notes/R1.md
  - Serves: "three identical entries leave the caller no key to choose among the duplicate `## Meeting` sections."
  - Gate: `cd shell/src-tauri && cargo test --lib mcp::tests::duplicate_titled_sections_are_listed_with_positions` → `1 passed`
- [x] R2 — When `get_meeting_note` is given a `date` and a `section` from the listing, it shall return exactly that section's heading and body (including for duplicate titles); positions count the same non-empty `## ` headings in document order as R1; when `title` is also supplied it must agree with that heading, and a non-positive/non-integer/out-of-range `section` or a mismatch shall be a tool error. The gate test includes a blank `## ` heading and asserts reading skips it by the same counting rule as listing.
  · evidence: docs/evidence/2026-12-24/distinguish-duplicate-meeting-notes/R2.md
  - Serves: "no `title` value can reach the second or third `## Meeting` section, so the transcript is unreachable."
  - Gate: `cd shell/src-tauri && cargo test --lib mcp::tests::duplicate_titled_sections_are_readable_by_position` → `1 passed`
- [x] R3 — When `get_meeting_note` is given a duplicated `title` without `section`, it shall return a tool error naming the number of matching sections and the `section` argument, never silently returning the first section; a unique title, a whole-day read and all existing date/path/vault refusals shall behave as before.
  · evidence: docs/evidence/2026-12-24/distinguish-duplicate-meeting-notes/R3.md
  - Serves: "the duplicate-title read succeeds with the empty first heading and hides that the title was ambiguous."
  - Gate: `cd shell/src-tauri && cargo test --lib mcp::tests::duplicate_title_read_refuses_ambiguity` → `1 passed`
- [x] R4 — The repository shall carry `scripts/northstar/distinguish-duplicate-meeting-notes.sh` that runs the three guarantee tests, prints their passing count as one number, and exits 0 only when the count equals the target.

  · evidence: docs/evidence/2026-12-24/distinguish-duplicate-meeting-notes/R4.md
  - Serves: the feature's northstar number must be reproducible on this Mac after the change lands.
  - Gate: `bash scripts/northstar/distinguish-duplicate-meeting-notes.sh` → `3`

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS` (the same commands are in
`AGENTS.md` §4). R1–R3 touch the Rust shell and name their own `cargo test --lib` gates above;
R4 adds a bash script with its own gate.

## 4. Out of scope

- Changing the writer's default title, the daily note format or existing vault files.
- Adding a new MCP tool, a Settings control or any desktop UI change.
- Returning duplicate sections concatenated, or parsing Markdown beyond the existing `## ` heading rule.
- Write, delete or archive tools for meeting notes.

## 5. History

- 2026-12-24 — PRD written from QA issue #288's duplicate-title evidence and the current MCP reader.
- 2026-12-24 — Review follow-up: one counting rule for blank `## ` headings (skipped by both list and get), `section` applies to every listed entry, R2 limits errors to non-positive/non-integer/out-of-range/mismatch, and the limit semantics are cited from the current reader.
- 2026-12-24 — Review follow-up: stated that the raw `## ` line rule wins over Markdown fence parsing, and mirrored the blank-heading fixture in the R2 gate test.
- 2026-12-24 — R1 implemented: `list_meeting_notes` entries carry a per-day 1-based `section` position skipping blank `## ` headings; evidence in `docs/evidence/2026-12-24/distinguish-duplicate-meeting-notes/R1.md`.
- 2026-12-24 — R2 implemented: `get_meeting_note` accepts a 1-based `section` position, compares an optional `title` with that heading, and refuses non-positive/non-integer/out-of-range positions and mismatches; evidence in `docs/evidence/2026-12-24/distinguish-duplicate-meeting-notes/R2.md`.
- 2026-12-24 — R3 implemented: a duplicated title without `section` is refused with the match count and the `section` argument, while unique-title, whole-day and existing date/path/vault refusals stay unchanged; evidence in `docs/evidence/2026-12-24/distinguish-duplicate-meeting-notes/R3.md`.
- 2026-12-24 — Review follow-up: listing reads titles only through the shared `section_heading` rule, `section` parsing uses `usize::try_from`, the R2 test covers a day with no `## ` sections, and all four evidence files were re-run and re-recorded on this head (the four-test count jump came from the stage sync in `14d268de`).
- 2026-12-24 — Northstar measured at 3/3 (`bash scripts/northstar/distinguish-duplicate-meeting-notes.sh` → `3`, exit 0); evidence in `docs/evidence/2026-12-24/distinguish-duplicate-meeting-notes/northstar.md`.
- 2026-12-31 — Northstar re-measured at 3/3 (`bash scripts/northstar/distinguish-duplicate-meeting-notes.sh` → `3`, exit 0); at-target audit of the MCP meeting-note tools found no dead path or friction; evidence in `docs/evidence/2026-12-31/distinguish-duplicate-meeting-notes/northstar.md`.
