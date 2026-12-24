#!/usr/bin/env bash
# Northstar for local-context-mcp (docs/prd/local-context-mcp.md).
#
# Prints one number on stdout: how many of the feature's five shipped
# guarantees hold — the headless stdio server completes MCP initialize and
# lists its tools, the capture tools filter metadata and look up one record,
# memory search returns cited hits, the meeting tools list and read vault notes,
# and the server exposes only read-only local tools with clean stdout. Exits 0
# only at the target (5); diagnostics stay on stderr.
set -uo pipefail

# shellcheck source=scripts/northstar/lib.sh
. "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

northstar_slug="local-context-mcp"

root="$(git rev-parse --show-toplevel)" || {
  echo 0
  exit 1
}
cd "$root" || {
  echo 0
  exit 1
}

n=0

list="$(cd shell/src-tauri && cargo test --lib -- --list 2>&1)" || {
  printf 'local-context-mcp northstar: cargo test --list failed, so no rust leg ran\n' >&2
  printf '%s\n' "$list" >&2
  list=""
}

northstar_rust_leg mcp::tests::serves_initialize_and_tools_list \
  "initialize handshake and tools/list"

northstar_rust_leg mcp::tests::capture_tools_filter_and_lookup \
  "capture metadata filter and lookup"

northstar_rust_leg mcp::tests::memory_search_returns_cited_hits \
  "cited memory search"

northstar_rust_leg mcp::tests::meeting_tools_list_and_read_vault_notes \
  "meeting note list and read"

northstar_rust_leg mcp::tests::read_only_local_tools_and_clean_stdout \
  "read-only local tools and clean stdout"

echo "$n"
test "$n" -eq 5
