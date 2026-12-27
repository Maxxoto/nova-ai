# RFC-0029 — Address meeting note sections by position so duplicate titles stay readable

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-0020](RFC-0020-local-context-mcp.md) (Local context MCP server)
- **Relates to:** [RFC-0019](RFC-0019-meeting-context-notes.md) (daily vault note sections) · [RFC-0020](RFC-0020-local-context-mcp.md) (meeting-note tools)
- **Covers (PRD):** [`docs/prd/distinguish-duplicate-meeting-notes.md`](../prd/distinguish-duplicate-meeting-notes.md)
- **Measured on:** macOS 26.0.1 (25A362), Apple M4 — QA issue #288 evidence on `origin/stage` `4619382e`, debug build
- **Milestone:** post-M3 — a repair to the shipped local-context MCP meeting-note reader

---

## 1. Summary

`list_meeting_notes` already walks every `## <title>` heading in each daily
vault note, but it returns only `date`, `title` and `path`
(`shell/src-tauri/src/mcp.rs:251-258`). `get_meeting_note` then selects a section
only by title through `extract_section`, which stops at the first matching
heading (`shell/src-tauri/src/mcp.rs:275-279`, `:346-369`). Because an unnamed
meeting is always written under the same default title, `Meeting`
(`shell/src-tauri/src/meeting_note.rs:37`), a day with several meetings produces
several identical `## Meeting` headings. QA issue #288 observed three of them in
`2026-12-23.md`; `list_meeting_notes` returned three indistinguishable
`{date, title, path}` entries and `get_meeting_note({date:"2026-12-23",
title:"Meeting"})` returned only the first empty section, `"## Meeting"`.

**The decision:** a listed meeting-note entry carries a 1-based `section`
position among the day's `## ` headings; `get_meeting_note` accepts an optional
`section` argument selecting that exact heading, and a title-only lookup of a
duplicated title becomes a tool error that names the match count and asks for
`section` instead of silently returning the first one. Whole-day reads,
unique-title reads, path containment and read-only behaviour are unchanged.

## 2. Motivation

- **A user's agent cannot read the meeting that actually has the transcript.**
  On a real day (`2026-12-23.md`), the first `## Meeting` section was empty, the
  second held one line and the third held the full transcript; only the day
  read exposed the later two (QA issue #288). The agent doing the follow-up work
  receives an empty heading and has no tool argument that can reach the content.
- **The listing promises distinguishable items and does not deliver them.** Three
  entries with the same `date`, `title` and `path` leave the caller no key to
  choose between them, so the listing cannot be used to drive a read.
- **Changing the writer only would not repair existing vault notes.** The
  default title is part of the established note format and existing daily notes
  already contain duplicate headings; the reader has to make those readable.
- **The wrong answer is silent.** Today the duplicate-title read succeeds with
  `"## Meeting"`, so a client believes it retrieved the note instead of learning
  that the title is ambiguous.

## 3. Scope

### In

1. `list_meeting_notes` includes a unique 1-based `section` position for every
   listed `## <title>` section, counted within that day's note in document order.
2. `get_meeting_note` accepts an optional `section` argument and returns exactly
   that heading's section, including its heading and body; when `title` is also
   supplied it must match that section's heading.
3. `get_meeting_note` with a duplicated `title` and no `section` returns a tool
   error naming how many sections carry the title and that `section` selects one,
   while a unique title, a whole-day read and every existing path/date refusal
   keep today's behaviour.
4. Tests and a `scripts/northstar/distinguish-duplicate-meeting-notes.sh` check
   count the three shipped guarantees.

### Out

- **Changing the writer's default title or rewriting existing vault notes** — a
  write-side rename cannot repair other people's already-written daily notes and
  changes the note format RFC-0019 owns.
- **Adding a new MCP tool or a desktop Settings control** — the existing two
  meeting tools are the surface; no desktop pixels move.
- **Returning duplicate matches concatenated when no `section` is given** — a
  concatenated response still hides which heading each body belongs to and makes
  a caller parse headings again.
- **Parsing Markdown beyond the existing `## ` heading rule** — fenced code
  blocks and other heading levels stay outside the daily-note format.

## 4. Detailed Design

### 4.1 What the system does today

- `list_meeting_notes` (`shell/src-tauri/src/mcp.rs:212-263`) reads every vault
  file named as a day, sorts the days newest-date first (`b.0.cmp(&a.0)`, `:233`),
  and loops over `text.lines()`, treating any line starting with `## ` as a
  section and pushing `{date, title, path}` with no position (`:247-263`). Blank
  `## ` headings are already skipped (`if !title.is_empty()`, `:253`), and `limit`
  comes from `arg_limit(args, 20, 100)` (`:213`): the default is 20 with a maximum
  of 100, and the loop stops once that many listed sections are collected
  (`:237-239`, `:248-250`), not that many days. Every duplicate heading therefore
  produces an identical object.
- The reader is deliberately line-based: any raw line starting with `## ` is a
  heading, even inside a fenced code block, because fences are not parsed. That
  existing `## ` line rule wins over a Markdown-aware reading, matching the out-of-
  scope note in §3.
- `get_meeting_note` validates `date`, resolves the vault path through
  `meeting_note::daily_note` and, when a `title` is supplied, calls
  `extract_section(&markdown, &title)` (`shell/src-tauri/src/mcp.rs:266-289`).
- `extract_section` scans from the top, sets `in_section` on the first heading
  whose trimmed text equals the wanted title, and breaks at the next `## `
  heading (`shell/src-tauri/src/mcp.rs:346-369`). There is no way for a caller to
  reach a later heading with the same title.
- `meeting_note::render` substitutes `DEFAULT_TITLE` (`"Meeting"`) when a title
  is blank (`shell/src-tauri/src/meeting_note.rs:34-55`), and `append` appends a
  new `## <heading>` section to the day file (`:287-315`), so duplicate headings
  are normal data.
- QA issue #288's stdio session on build `4619382e` recorded the three
  `2026-12-23` sections and the empty `"## Meeting"` response, and the current
  code at the lines above is unchanged.

### 4.2 The decision

Each `## <title>` section in a daily note has a stable address within that
read: its 1-based position among the day's non-empty `## ` headings in the
file. Blank `## ` headings (a `## ` line whose trimmed title is empty) are
skipped, not counted and not listed, by the same shared helper in both listing
and reading.

| Option | Cost | Why rejected |
| --- | --- | --- |
| Address by 1-based `section` position in the day's `## ` headings | Small change in `mcp.rs`: collect sections once, list each with its index, read by index | Chosen: works for existing duplicate notes, no new persistent identifier, one integer distinguishes every section |
| Make the writer disambiguate titles on future writes | Changes `meeting_note.rs` and the note format; existing vault notes stay broken | The reported damage is already on disk; a reader fix must reach it |
| Return all matching sections joined when `title` is duplicated | No new argument | The caller still cannot tell which heading owns which body, and a concatenated document hides the ambiguity instead of resolving it |
| Add a separate `get_meeting_section` tool | New tool name and schema | Duplicates the existing meeting tool; `get_meeting_note` already owns titled-section reads |
| Use line numbers as the selector | Line numbers shift on every append | Position among headings changes less often and matches the list order callers see |

### 4.3 Measurement protocol

On the development Mac (macOS 26.0.1, Apple M4, debug build), run the three cargo
tests and the northstar script:

```bash
cd shell/src-tauri && cargo test --lib mcp::tests::duplicate_titled_sections_are_listed_with_positions
cd shell/src-tauri && cargo test --lib mcp::tests::duplicate_titled_sections_are_readable_by_position
cd shell/src-tauri && cargo test --lib mcp::tests::duplicate_title_read_refuses_ambiguity
bash scripts/northstar/distinguish-duplicate-meeting-notes.sh
```

The northstar script prints `3` and exits 0 only when all three tests pass; the
target is `3`. Both the R1 gate fixture
(`mcp::tests::duplicate_titled_sections_are_listed_with_positions`) and the R2
gate fixture (`mcp::tests::duplicate_titled_sections_are_readable_by_position`)
include a blank `## ` heading and assert their own side of the same
non-empty-heading rule: R1 that listing skips it, R2 that reading skips it when
counting positions.

### 4.4 Packaging

No new crate, binary, feature flag or bundle artifact. The existing shell binary's
`mcp` subcommand gains one optional argument and one response field; the build
carries no new dependency.

### 4.5 Rollback

Revert the commit that changes `shell/src-tauri/src/mcp.rs` and removes the
northstar script. No schema, settings file, vault note or persisted state is
written, so rollback is a code revert and a rebuild of the shell binary.

## 5. Interfaces and data structures

- `list_meeting_notes` response entries become
  `{date, title, path, section}` where `section` is the 1-based position of that
  `## <title>` heading among the day's non-empty `## ` headings in document
  order, after newest-date ordering; blank `## ` headings are skipped in both
  listing and reading by one shared helper. The `limit` still bounds the number
  of listed sections (default 20, maximum 100, as today), not the number of days.
- `get_meeting_note` accepts an optional `section` argument: when present it must
  be a positive integer selecting the 1-based non-empty `## ` heading in that
  day's note.
  The response keeps `{date, title, path, markdown}` where `title` is the selected
  heading's trimmed text and `markdown` is that section including its heading.
- When both `section` and `title` are supplied they must agree; a mismatch, a
  non-positive/non-integer/out-of-range `section`, a missing date note or an
  escaping path is a tool error.
- When `section` is absent and `title` matches exactly one heading, behaviour is
  unchanged: that section is returned. When `title` matches more than one heading,
  the result is a tool error naming the match count and telling the caller to pass
  `section`. With neither `section` nor `title`, the whole-day markdown is returned
  as today.
- No persisted data structure, settings key, desktop command or vault write is
  added.

## 6. Risks and failure modes

| Risk | How it shows up | Mitigation |
| --- | --- | --- |
| The note changes between list and read | `section` points to a different heading or past the end | Out-of-range is a tool error naming the day and section; callers re-list before reading, and no stale identifier is persisted |
| A caller depends on the old silent first-match for duplicate titles | An old client receives a tool error instead of the first empty section | The error names the count and the `section` argument; a unique title and a whole-day read still work unchanged, and the old response was the wrong meeting |
| Heading order differs between list and get | Listing returns sections in a different order than the day file | Both read the same `## ` line rule in file order; one helper collects the day's sections for both paths |
| An empty heading produces a position mismatch | Blank `## ` headings are skipped by one shared helper in both list and get | Count positions using the same skip-empty-heading rule in both paths; the R1 gate test `mcp::tests::duplicate_titled_sections_are_listed_with_positions` includes a blank `## ` heading and asserts listing skips it, and the R2 gate test `mcp::tests::duplicate_titled_sections_are_readable_by_position` includes the same fixture and asserts reading skips it |
| Path or date validation regresses | Traversal or symlink escapes the vault | Keep the existing `is_day`, `daily_note` containment and error tests in the meeting-tools suite green |

## 7. Open questions

1. Should future meetings be written under distinct default titles so a human sees
   which is which in Obsidian? Not blocking: this RFC fixes reading existing
   duplicate sections, and the writer format stays as RFC-0019 owns it.

## 8. Dependencies

| Dependency | Kind | Version or pin | Why |
| --- | --- | --- | --- |
| `serde_json` | crate | already in `shell/src-tauri/Cargo.toml` | Existing MCP request/response values |
| [RFC-0019](RFC-0019-meeting-context-notes.md) | RFC | implemented | Daily vault note layout and `## <title>` sections |
| [RFC-0020](RFC-0020-local-context-mcp.md) | RFC | implemented | The `mcp` stdio server, tools and read-only store rules |

## 9. Acceptance mapping

| RFC section | Decision | PRD requirement | Gate |
| --- | --- | --- | --- |
| §4.2, §5 | List each section with its 1-based position | `R1` | `cd shell/src-tauri && cargo test --lib mcp::tests::duplicate_titled_sections_are_listed_with_positions` → `1 passed` |
| §4.2, §5 | Read one section by `section`, with `title` agreement | `R2` | `cd shell/src-tauri && cargo test --lib mcp::tests::duplicate_titled_sections_are_readable_by_position` → `1 passed` |
| §4.2, §5 | Refuse ambiguous title-only reads, keep unique and whole-day reads | `R3` | `cd shell/src-tauri && cargo test --lib mcp::tests::duplicate_title_read_refuses_ambiguity` → `1 passed` |
| §4.3 | Reproducible three-guarantee northstar | `R4` | `bash scripts/northstar/distinguish-duplicate-meeting-notes.sh` → `3` |

## 10. Milestone alignment

Post-M3 repair to the shipped local-context MCP feature. It unblocks reading
meeting notes from real vaults where unnamed meetings reused the default title;
it is independent of desktop UI work and does not change the MCP handshake or
the other four tools.

## 11. Changelog

- 2026-12-24 — RFC written.
- 2026-12-24 — Review follow-up: one non-empty-heading counting rule for list and get (blank `## ` headings skipped), current `limit` semantics recorded in §4.1/§5, and the blank-heading assertion named in the R1 test.
- 2026-12-24 — Review follow-up: §4.1 facts confirmed against `mcp.rs:212-263` (limit, skip, newest-date sort), the raw `## ` line rule stated to win over Markdown fence parsing, and the blank-heading fixture mirrored in the R2 gate.
