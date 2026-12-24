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


if northstar_rust_test mcp::tests::serves_initialize_and_tools_list; then
  n=$((n + 1))
else
  printf 'local-context-mcp northstar leg failed: initialize handshake and tools/list\n' >&2
fi

if northstar_rust_test mcp::tests::capture_tools_filter_and_lookup; then
  n=$((n + 1))
else
  printf 'local-context-mcp northstar leg failed: capture metadata filter and lookup\n' >&2
fi

if northstar_rust_test mcp::tests::memory_search_returns_cited_hits; then
  n=$((n + 1))
else
  printf 'local-context-mcp northstar leg failed: cited memory search\n' >&2
fi

if northstar_rust_test mcp::tests::meeting_tools_list_and_read_vault_notes; then
  n=$((n + 1))
else
  printf 'local-context-mcp northstar leg failed: meeting note list and read\n' >&2
fi

if northstar_rust_test mcp::tests::read_only_local_tools_and_clean_stdout; then
  n=$((n + 1))
else
  printf 'local-context-mcp northstar leg failed: read-only local tools and clean stdout\n' >&2
fi

echo "$n"
test "$n" -eq 5
