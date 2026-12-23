---
feature: local-context-mcp
branch: feat/local-context-mcp
base: stage
rfc: docs/rfc/RFC-0020-local-context-mcp.md
surface: shell
visual: false
order: 230
depends: []
---

# Local context MCP

- **Owner:** Maxxoto
- **Status:** Proposed — awaiting review
- **Refs:** `shell/src-tauri/src/main.rs:3-5` (no subcommand, always launches the GUI) ·
  `shell/src-tauri/src/capture_store.rs:1060-1088` (capture index columns, metadata only) ·
  `shell/src-tauri/src/memory.rs:1102-1129` (memory search behind reverse RPC only) ·
  `shell/src-tauri/src/meeting_note.rs:295-315` (vault daily note push) ·
  `shell/src-tauri/tauri.conf.json:5` (`com.ruoxi.shell`) · RFC-0020 §4.2 and §5

## 1. Problem

An external coding agent on this Mac cannot reach Ruoxi's local captures, memory or meeting
notes. No MCP server exists anywhere in the repository, and the shell binary only launches
the desktop app:

```
$ grep -rniE 'modelcontextprotocol|\bmcp\b' docs/prd docs/rfc src shell/src-tauri/src shell/ui/src | wc -l
       0
$ sed -n '3,5p' shell/src-tauri/src/main.rs
fn main() {
    nova_shell::run()
}
```

The data an agent needs is already stored locally: captures carry `capture_id`, `day`,
`app` and `window_title` in SQLite (`capture_store.rs:1060-1088`); memory search is
implemented but reachable only through the sidecar's internal reverse RPC
(`memory.rs:1102-1129`); meeting notes land as `## <title>` sections of the configured
vault's `<YYYY-MM-DD>.md` (`meeting_note.rs:295-315`, `settings.rs:326-331`). The only way
to use that context from Claude Code, Cursor or Codex today is to copy it by hand.

Cost: a developer re-copies screen state, remembered facts and meeting notes into an
assistant that sits one window away from the answer, and the local memory Ruoxi already
built stays stranded inside the app.

## 2. Solution

Add a headless `mcp` subcommand to the existing shell binary that speaks MCP JSON-RPC 2.0
over newline-delimited stdio and exposes five read-only tools — `search_captures`,
`get_capture`, `search_memory`, `list_meeting_notes`, `get_meeting_note` — reading the
existing capture store, memory store and configured Obsidian vault through read-only store
openers. The server never opens a port, never writes user data and ships no UI change; a
local client opts in by naming the command in its own MCP configuration.

| Rejected | Reason |
| --- | --- |
| Python MCP server in the sidecar | Stores and their schemas are Rust-owned; duplicating them in Python drifts and still needs a running GUI |
| Separate helper binary or crate | Adds package, signing and notarization work for no new capability; the shell binary already exists |
| Localhost HTTP/SSE server | A listening port and token surface conflict with the offline local-first posture (RFC-0009) |
| Write, delete or insertion tools | Writes need an approval model the PRD does not define; read-only is the smallest useful slice |
| OCR or image-content search | The capture store has no text column; RFC-0003 line 36 keeps OCR out of v0 and it is its own feature |
| A Settings screen for MCP | Nothing in the desktop UI changes; client configuration is the opt-in and no dead control is added |

## Northstar

- **Metric:** Count of the feature's five guarantees that hold: the headless stdio server completes MCP initialize and lists its tools, the capture tools filter metadata and look up one record, memory search returns cited hits, the meeting tools list and read vault notes, and the server exposes only read-only local tools with clean stdout
- **Command:** `bash scripts/northstar/local-context-mcp.sh` → one number on stdout, exit 0 only when the count equals the target
- **Target:** 5
- **Last measured:** not yet measured

## 3. Requirements

- [x] R1 — When the shell binary is started with the `mcp` argument, it shall serve MCP over
  newline-delimited stdio without launching a window: answer `initialize` with its protocol
  version, server info and tools capability, ignore `notifications/initialized`, answer
  `ping`, list its five tools on `tools/list`, reject an unknown method with JSON-RPC error
  `-32601`, and exit cleanly when stdin closes. · evidence: docs/evidence/2026-12-24/local-context-mcp/R1.md
  - Serves: no external agent can reach the local stores today.
  - Gate: `cd shell/src-tauri && cargo test --lib mcp::tests::serves_initialize_and_tools_list` → `1 passed`
- [x] R2 — When a client calls `search_captures`, the server shall filter captures by a
  case-insensitive substring over `capture_id`, `app` and `window_title` plus optional
  `day`, exact `app` and a 1–50 `limit` (all supplied filters ANDed; with no filter, the
  newest captures), returning metadata (no image bytes) newest first; `get_capture` shall
  return one record with its absolute image path and report a missing id as a tool error
  instead of crashing. · evidence: docs/evidence/2026-12-24/local-context-mcp/R2.md
  - Serves: an agent cannot find the capture of what the user just saw.
  - Gate: `cd shell/src-tauri && cargo test --lib mcp::tests::capture_tools_filter_and_lookup` → `1 passed`
- [x] R3 — When a client calls `search_memory` with a query, optional memory types and a
  `k` clamped to 1–10, the server shall return the ranked hits from the existing memory
  store with `id`, `kind`, `created`, `snippet`, `score` and `source_refs`, excluding
  archived notes. · evidence: docs/evidence/2026-12-24/local-context-mcp/R3.md
  - Serves: remembered facts stay trapped in the app and cannot be cited by an outside agent.
  - Gate: `cd shell/src-tauri && cargo test --lib mcp::tests::memory_search_returns_cited_hits` → `1 passed`
- [x] R4 — When a client calls `list_meeting_notes`, the server shall list `date`, `title`
  and `path` for the meeting note sections in the configured vault newest-first (up to the
  requested 1–100 limit) and report an unconfigured or missing vault as a tool error;
  `get_meeting_note` shall return the requested day's markdown or one named `## <title>`
  section, refusing an unknown date/title and any path that resolves outside the vault. · evidence: docs/evidence/2026-12-24/local-context-mcp/R4.md
  - Serves: meeting decisions and action items cannot be read by the agent doing the follow-up work.
  - Gate: `cd shell/src-tauri && cargo test --lib mcp::tests::meeting_tools_list_and_read_vault_notes` → `1 passed`
- [x] R5 — While the server runs, it shall advertise only read-only tools, never write,
  create, migrate or mutate a store, setting or vault note (including on an empty data
  directory), and keep stdout valid JSON-RPC with diagnostics on stderr only. · evidence: docs/evidence/2026-12-24/local-context-mcp/R5.md
  - Serves: a local helper must not silently alter the user's private data or break the protocol stream.
  - Gate: `cd shell/src-tauri && cargo test --lib mcp::tests::read_only_local_tools_and_clean_stdout` → `1 passed`

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. R1–R5 are Rust and
name their own `cargo test --lib` gates above.

## 4. Out of scope

- OCR, image-content search or text extraction from captures.
- Write, delete, archive or insert tools for captures, memory or notes.
- HTTP/SSE transport, listening ports, auth tokens or a cloud relay.
- A Settings or panel control for MCP; no desktop pixels move.
- A composite `recent_activity` tool or ranking across stores.
- Changes to the sidecar, CLI or Telegram front doors.

## 5. History

- 2026-12-24 — PRD written.
- 2026-12-24 — review feedback: clarified the no-filter `search_captures` result and the
  read-only settings/journal/search details in RFC-0020.
- 2026-12-24 — second review pass: made the protocol version answer unconditional, named
  the read-only memory search, and distinguished an absent settings file from an unreadable
  or invalid one in RFC-0020.
- 2026-12-24 — R1 done: the `mcp` subcommand serves the initialize handshake, ping, five-tool
  `tools/list` and `-32601` unknown-method error over newline-delimited stdio and exits on
  EOF; evidence in `docs/evidence/2026-12-24/local-context-mcp/R1.md`.
- 2026-12-24 — R2 done: `tools/call` serves `search_captures` over a read-only capture
  opener with case-insensitive metadata filtering, ANDed filters and newest-first
  ordering, and `get_capture` returns one record plus its absolute image path while a
  missing id is a tool error; evidence in
  `docs/evidence/2026-12-24/local-context-mcp/R2.md`.
- 2026-12-24 — R3 done: `tools/call` serves `search_memory` over a read-only memory opener
  with a shared `search_read_only` query path, cited hits, optional type filtering, clamped
  `k` and archived-note exclusion, without writing `last_accessed`; evidence in
  `docs/evidence/2026-12-24/local-context-mcp/R3.md`.
- 2026-12-24 — R4 done: `tools/call` serves `list_meeting_notes` and
  `get_meeting_note` over the configured vault read through checked settings,
  lists `## <title>` sections newest date first, returns one day's markdown or
  one section, and refuses unknown dates/titles and escaping paths; evidence in
  `docs/evidence/2026-12-24/local-context-mcp/R4.md`.
- 2026-12-24 — R5 done: `tools/list` advertises only the five read-only local
  tools, an empty or missing data directory stays untouched after every tool
  call, a populated capture/memory/settings/vault tree is byte-for-byte
  unchanged, and stdout carries only JSON-RPC while diagnostics go to stderr;
  added the five-leg `scripts/northstar/local-context-mcp.sh` command; evidence
  in `docs/evidence/2026-12-24/local-context-mcp/R5.md`.
