# RFC-0020 — Expose local captures, memory and meeting notes through a read-only stdio MCP server

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-0001](RFC-0001-desktop-companion.md) (Ruoxi desktop companion)
- **Relates to:** [RFC-0003](RFC-0003-screen-capture.md) (capture store) · [RFC-0006](RFC-0006-memory-system.md) (memory store) · [RFC-0008](RFC-0008-base-tools.md) (read-only local tools, no shell/FS access) · [RFC-0009](RFC-0009-privacy-offline.md) (offline and local-first) · [RFC-0019](RFC-0019-meeting-context-notes.md) (vault meeting notes)
- **Covers (PRD):** [`docs/prd/local-context-mcp.md`](../prd/local-context-mcp.md)
- **Measured on:** macOS 26.0.1, Apple M4, debug shell build from `origin/stage` `7bfc116b`
- **Milestone:** post-M3 — a productivity surface over the shipped local stores

---

## 1. Summary

An external coding agent cannot ask Ruoxi what is already on this Mac. There is no MCP
server in the repository — `grep -rniE 'modelcontextprotocol|\bmcp\b' docs/prd docs/rfc src
shell/src-tauri/src shell/ui/src | wc -l` prints `0` — and the shell binary always launches
the desktop app: `shell/src-tauri/src/main.rs:3-5` calls `nova_shell::run()` and accepts no
subcommand.

The data such an agent needs is already local and indexed: captures in SQLite with
`capture_id`, `day`, `app`, `window_title` and `path` (`shell/src-tauri/src/capture_store.rs:1060-1088`),
memory search in `MemoryStore::search` (`shell/src-tauri/src/memory.rs:741`) exposed only
through the sidecar's internal reverse RPC (`shell/src-tauri/src/memory.rs:1102-1129`), and
meeting notes appended as `## <title>` sections of `<vault>/<YYYY-MM-DD>.md`
(`shell/src-tauri/src/meeting_note.rs:295-315`, vault configured at
`shell/src-tauri/src/settings.rs:326-331`).

**The decision:** add a headless `mcp` subcommand to the existing shell binary that speaks
MCP JSON-RPC 2.0 over newline-delimited stdio and exposes five read-only tools —
`search_captures`, `get_capture`, `search_memory`, `list_meeting_notes`,
`get_meeting_note` — reading the same stores through read-only store openers. No network,
no writes, no new dependency, no UI change.

## 2. Motivation

- A user working in Claude Code, Cursor or Codex copies screen state, memories and meeting
  notes out of Ruoxi by hand. The 2026 productivity research note (`RESEARCH-productivity-2026-12-23.md`)
  ranked a local context MCP as the highest-value gap because the stores exist but no
  external agent can reach them.
- The stores are local-first by design (RFC-0009); exposing them only over stdio keeps the
  data on this Mac and lets the user choose which local client spawns the server.
- The sidecar's reverse RPC (`memory.search`, `capture.lookup`, `timeline.query`) only
  serves a running shell process; an external agent has no shell handle and no port.
- A read-only surface is the smallest safe step: RFC-0008 §4.2 already rejects general
  filesystem and shell tools, and write tools need their own trust and approval design.

## 3. Scope

### In

1. `mcp` subcommand on the existing `nova-shell` binary: first argument `mcp`, optional
   `--data-dir <path>`, no window, no Tauri builder, exits on stdin EOF.
2. MCP JSON-RPC 2.0 over newline-delimited stdio: `initialize`, `notifications/initialized`,
   `ping`, `tools/list`, `tools/call`; errors for unknown method/tool; logs only on stderr.
3. Five read-only tools over the existing stores: `search_captures`, `get_capture`,
   `search_memory`, `list_meeting_notes`, `get_meeting_note`.
4. Read-only store openers that never create, migrate, rebuild or mutate a capture/memory
   index, file or setting.
5. Unit tests in the shell crate and a northstar script counting the five guarantees.

### Out

- **OCR or image-content search:** RFC-0003 line 36 excludes OCR from v0; the capture store
  has no text column (`capture_store.rs:1060-1088`), and adding text extraction is its own
  model, index and retention feature.
- **Write, delete, archive or insert tools:** every write needs an approval/trust model
  that RFC-0008 does not define for an external client; this RFC is read-only.
- **HTTP/SSE transport, listening ports or auth tokens:** a socket is a network surface
  against RFC-0009's offline posture; stdio is spawned explicitly by the user's client.
- **A Settings screen or toggle:** nothing the desktop UI renders changes; enabling the
  server is putting its invocation in the client's own MCP configuration.
- **A composite `recent_activity` feed:** it is a ranking decision over three stores and can
  be composed by the caller from the five tools; no need to freeze a ranking in v0.
- **Any change to the sidecar, CLI or Telegram front doors:** the shell crate owns the
  stores and the binary, so the server lives there.

## 4. Detailed Design

### 4.1 What the system does today

- `main.rs:3-5` unconditionally runs `nova_shell::run()`; no argument parsing exists.
- Captures are rows in SQLite (`capture_store.rs:1060-1088`) with metadata columns only;
  `CaptureStore::timeline` filters exact `day`, `app` and `scope` (`capture_store.rs:450-473`).
  There is no substring search over `app`, `window_title` or `capture_id`.
- Memory search is `MemoryStore::search(query, kinds, k)` (`memory.rs:741`) with FTS5/BM25
  and time-aware filters; `MemoryRouter::search` (`memory.rs:1111-1129`) exposes it only to
  the sidecar's reverse RPC and clamps `k` to `1..=10`.
- Meeting notes are appended to `<vault>/<YYYY-MM-DD>.md` under `## <title>` headings
  (`meeting_note.rs:295-315`); the vault path is `settings.vault_path`
  (`settings.rs:326-331`).
- Both stores' `open` paths create directories and schemas when missing
  (`capture_store.rs:223-240`, `memory.rs:266-282`), so simply calling them from a helper
  process would write to the user's data directory.

### 4.2 The decision

Add `shell/src-tauri/src/mcp.rs` and dispatch `mcp` in `main.rs` before `run()`. The server
speaks MCP JSON-RPC 2.0, one JSON object per line, on stdin/stdout, and calls the existing
stores through read-only openers added to `capture_store.rs` and `memory.rs`.

| Option | Cost | Why rejected |
| --- | --- | --- |
| Python MCP server in the sidecar | Needs the GUI shell or a second copy of SQLite path/schema rules; stores are Rust-owned | Duplicates store logic and drifts from schemas in `capture_store.rs`/`memory.rs` |
| Separate Rust binary/crate | New package, packaging and notarization work; same code duplicated | The shell binary is already installed and signed; a subcommand adds no bundle artifact |
| HTTP server on localhost | Port, auth token, CSRF/origin handling, network surface | Violates the stdio-only, no-network boundary in RFC-0009 and opens a listening socket |
| Shell/exec or filesystem tools | Powerful but arbitrary local access | RFC-0008 §4.2 explicitly rejects general FS and shell access for screen-derived context |
| Add OCR to `search_captures` | New model, index and storage | Separate feature; RFC-0003 line 36 keeps OCR out of v0 |
| Open stores with existing `open()` | Simpler code | `open()` creates dirs/indexes and runs migrations, so a read-only call would mutate disk state |

### 4.3 Measurement protocol

The northstar command `bash scripts/northstar/local-context-mcp.sh` runs the five named
Rust tests (one per guarantee: handshake/list, capture tools, memory search, meeting tools,
read-only/clean stdout), counts the passing ones and prints that number; exit 0 only when
the count is 5. The baseline is 0 of 5 because `mcp.rs` does not exist yet. Measurements
run on the development Mac above with `cargo test --lib` against the shell crate.

### 4.4 Packaging

No crate feature, vendored library or new dependency: the server uses `serde_json` and
`std` already in `shell/src-tauri/Cargo.toml` (`serde_json = "1"`) and is compiled into the
existing `nova-shell` binary. The bundled app binary accepts the same `mcp` argument; in
development the client invokes `cargo run --quiet --manifest-path shell/src-tauri/Cargo.toml
-- mcp` or the built binary path. No extra resource ships in `tauri.conf.json`.

### 4.5 Rollback

Delete the `mcp` dispatch branch in `shell/src-tauri/src/main.rs`, the `mcp` module
declaration, and `shell/src-tauri/src/mcp.rs`; remove the read-only store openers if no
other caller uses them. Nothing migrates or persists state, so a rollback loses no data and
only removes the subcommand from the next build.

## 5. Interfaces and data structures

- CLI: `nova-shell mcp [--data-dir <path>]`. If `--data-dir` is absent, resolve the macOS
  app data directory for `com.ruoxi.shell` (`~/Library/Application Support/com.ruoxi.shell`,
  the Tauri identifier in `shell/src-tauri/tauri.conf.json:5`).
- Transport: one JSON-RPC 2.0 object per line on stdin/stdout; diagnostics on stderr only.
- Methods: `initialize` (returns `protocolVersion`, `capabilities.tools`, `serverInfo`),
  `notifications/initialized` (ignored), `ping` (`{}`), `tools/list` (five tool schemas),
  `tools/call` (`{name, arguments}` → `{content:[{type:"text", text:<JSON>}], isError?}`).
  `initialize` always answers protocol version `2025-06-18`, whatever version the client
  requests (the spec lets a server answer its own version; the server is built and tested
  only against `2025-06-18`, so it does not claim compatibility with earlier revisions).
  Unknown method → JSON-RPC error `-32601`; unknown tool → `isError: true` with message.
- `search_captures` args: `query?` (case-insensitive substring over `capture_id`, `app`,
  `window_title`), `day?` (`YYYY-MM-DD`), `app?` (exact), `limit?` (1..=50, default 20).
  All supplied filters are ANDed; with no `query`, `day` or `app` the call returns the
  newest `limit` captures across the whole store. Returns `{captures: [{capture_id, ts, day,
  scope, app, window_title, w_px, h_px, path}]}` newest first; metadata only, never image
  bytes.
- `get_capture` args: `capture_id` required. Returns the capture record plus `abs_path`
  resolved under the data directory; missing id is a tool error. `abs_path` is deliberate:
  the client opted in to the server and can open the screenshot itself instead of copying
  it through the protocol.
- `search_memory` args: `query` required, `types?` subset of `episodic|semantic|procedural`,
  `k?` clamped 1..=10 (default 5). Returns `{hits: [{id, kind, created, snippet, score,
  source_refs}]}` from a named `MemoryStore::search_read_only(query, kinds, k)` that shares
  the query, ranking and diversification of `MemoryStore::search` but skips its post-query
  `last_accessed` UPDATE (`memory.rs:866-873`), so a query never writes the index. Archived
  notes are excluded because `MemoryStore::archive` deletes the row from the `memory` table,
  calls `reindex()` to purge `memory_fts`, and moves the markdown to `memory/archive/`
  (`memory.rs:631-648`); `search` also joins `memory_fts` to the `memory` row
  (`memory.rs:767-770`), so a stale FTS entry cannot surface an archived note.
- `list_meeting_notes` args: `limit?` (1..=100, default 20). Returns `{notes: [{date,
  title, path}]}` newest date first from the configured vault; missing/unconfigured vault is
  a tool error naming the cause.
- `get_meeting_note` args: `date` (`YYYY-MM-DD`) required, `title?` optional. Returns
  `{date, title, path, markdown}`; with `title`, returns only that `## <title>` section;
  unknown date/title or a path resolving outside the vault is a tool error.
- Settings read: the server reads `<data_dir>/settings.json` through a pure checked helper
  (`settings::read_path_checked(path) -> Result<Option<Settings>, String>`, sharing
  `Settings::normalize` with `settings::read_path` at `settings.rs:534-544`); no file or
  directory is created. `NotFound` yields `Ok(None)`, so settings default with
  `vault_path: None` and the meeting tools answer the unconfigured-vault tool error. Any
  other read error or invalid JSON yields `Err(cause)`: the server logs it to stderr and the
  meeting tools return a tool error naming the cause, never misreporting a corrupt or
  permission-denied settings file as an unconfigured vault.
- Store openers: `CaptureStore::open_read_only(root)` and `MemoryStore::open_read_only(root)`
  open existing SQLite files read-only without creating directories, running migrations,
  rebuilding FTS or writing side files; absent stores read as empty. Neither store sets
  `PRAGMA journal_mode` (`grep -rn 'journal_mode' shell/src-tauri/src` returns no match), so
  both stay on SQLite's default DELETE journal (no `-wal` file to replay); each read-only
  connection sets `busy_timeout(5s)` (as `CaptureStore::open` already does,
  `capture_store.rs:229`).

## 6. Risks and failure modes

| Risk | How it shows up | Mitigation |
| --- | --- | --- |
| A log line on stdout corrupts the JSON-RPC stream | Client drops the connection on parse error | All diagnostics go to stderr; a test parses every stdout line as JSON while logging |
| Read-only open mutates the store | Helper process creates dirs/indexes or buzzes FTS | Dedicated read-only openers tested against an empty and a populated root with no new files and unchanged bytes |
| Path traversal through `date`/`title` or vault symlink | A crafted request reads outside the vault/data dir | Validate `date` as `YYYY-MM-DD`, reuse canonicalized vault containment from `meeting_note.rs`, resolve capture paths under the store root |
| Store locked by the running app or a hot rollback journal | Tool call blocks or errors | Journal mode is SQLite's default DELETE (no WAL `-wal` replay); each read-only connection sets `busy_timeout(5s)` and maps any open/query failure to a tool error, never a write or hang |
| An older store schema meets the read-only openers that deliberately skip migration | A tool call reports a SQL error such as `no such column` until the GUI app is opened once and migrates | Documented failure mode: the server never migrates on its own, and opening the app once updates the schema before the next tool call |
| Large result sets flood the client | Slow or truncated context | Hard caps: capture limit ≤50, memory k ≤10, note limit ≤100, snippets 160 chars; no image bytes returned |
| A local client reads data the user forgot exists | Privacy surprise | Read-only, stdio-only, spawned only by explicit client config; no port; offline by construction. `get_capture` deliberately returns `abs_path` so the configured client can open the screenshot file — an explicit grant, not an oversight |

## 7. Open questions

1. Should a later RFC add a Settings visibility row showing configured MCP clients? Not
   blocking: stdio has no server-side client registry to display, and the PRD does not add
   a UI control.

## 8. Dependencies

| Dependency | Kind | Version or pin | Why |
| --- | --- | --- | --- |
| `serde_json` | crate | already in `shell/src-tauri/Cargo.toml` (`1`) | JSON-RPC request/response parsing |
| `rusqlite` | crate | already in `shell/src-tauri/Cargo.toml` (`0.40.2`) | Read-only SQLite queries |
| [RFC-0003](RFC-0003-screen-capture.md) | RFC | implemented | Capture store schema and paths |
| [RFC-0006](RFC-0006-memory-system.md) | RFC | implemented | Memory files and FTS index |
| [RFC-0019](RFC-0019-meeting-context-notes.md) | RFC | implemented | Daily vault note layout and `## <title>` sections |

## 9. Acceptance mapping

| RFC section | Decision | PRD requirement | Gate |
| --- | --- | --- | --- |
| §5 Methods | `mcp` stdio handshake, `tools/list`, `ping`, unknown-method error | `R1` | `cd shell/src-tauri && cargo test --lib mcp::tests::serves_initialize_and_tools_list` → `1 passed` |
| §5 capture tools | `search_captures` metadata filter and `get_capture` lookup | `R2` | `cd shell/src-tauri && cargo test --lib mcp::tests::capture_tools_filter_and_lookup` → `1 passed` |
| §5 memory tool | `search_memory` delegates to `MemoryStore::search_read_only` with citations | `R3` | `cd shell/src-tauri && cargo test --lib mcp::tests::memory_search_returns_cited_hits` → `1 passed` |
| §5 meeting tools | list and read vault daily notes and titled sections | `R4` | `cd shell/src-tauri && cargo test --lib mcp::tests::meeting_tools_list_and_read_vault_notes` → `1 passed` |
| §4.2, §5 read-only | read-only openers, read-only tool list, clean stdout | `R5` | `cd shell/src-tauri && cargo test --lib mcp::tests::read_only_local_tools_and_clean_stdout` → `1 passed` |

## 10. Milestone alignment

Post-M3: the desktop app already ships captures, memory and meeting notes. This lands after
those stores exist and before any larger external-agent integration, because it exposes
existing data without changing the stores. It unblocks the OCR/text-search and meeting
action-item features, which can then appear as additional MCP tools without a new transport.

## 11. Changelog

- 2026-12-24 — RFC written.
- 2026-12-24 — review feedback: pinned the MCP protocol version and negotiation, stated the
  no-filter capture result, the archived-note exclusion and the write-free memory search,
  the read-only settings read, the default DELETE journal mode, and the deliberate
  `get_capture` `abs_path` grant.
- 2026-12-24 — second review pass: always answer `2025-06-18`, name
  `MemoryStore::search_read_only`, show the `memory` join and reindex that exclude archived
  notes, cite the journal-mode grep, and split absent settings from unreadable or invalid
  settings.
- 2026-12-24 — third review pass: document that read-only openers skip migration, so an
  older schema surfaces as a tool SQL error until the GUI app opens and migrates.
