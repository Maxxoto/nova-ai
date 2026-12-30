#!/usr/bin/env bash
# Northstar for restore-memory-port (docs/prd/restore-memory-port.md).
#
# Prints one number on stdout: how many of the feature's twelve pinned
# guarantees hold — the port resolves from the domain ports package, the
# adapter imports, a cleared thread reads back empty, other threads stay
# intact, clearing twice succeeds, long-term memory returns None for an
# unknown user and for every empty search shape, and stored memories return
# trimmed. Exits 0 only at the target (12); diagnostics stay on stderr.
set -uo pipefail

root="$(git rev-parse --show-toplevel)" || {
  echo 0
  exit 1
}
cd "$root" || {
  echo 0
  exit 1
}

tests=(
  'tests/unit/test_memory_port.py::test_port_resolves_from_domain_ports'
  'tests/unit/test_memory_adapter.py::test_adapter_module_imports'
  'tests/unit/test_memory_adapter.py::test_clear_conversation_memory_clears_thread'
  'tests/unit/test_memory_adapter.py::test_clear_conversation_memory_isolates_other_threads'
  'tests/unit/test_memory_adapter.py::test_clear_conversation_memory_is_idempotent'
  'tests/unit/test_memory_adapter.py::test_longterm_memory_absent_for_unknown_user_is_none'
  'tests/unit/test_memory_adapter.py::test_longterm_memory_returns_stored_memories_string'
  'tests/unit/test_memory_adapter.py::test_longterm_memory_empty_results_are_none[[]]'
  'tests/unit/test_memory_adapter.py::test_longterm_memory_empty_results_are_none[null]'
  'tests/unit/test_memory_adapter.py::test_longterm_memory_empty_results_are_none[{}]'
  'tests/unit/test_memory_adapter.py::test_longterm_memory_empty_results_are_none[]'
  'tests/unit/test_memory_adapter.py::test_longterm_memory_empty_results_are_none[[ ]]'
)

if out="$(uv run pytest -q "${tests[@]}" --disable-warnings)"; then
  rc=0
else
  rc=$?
  printf '%s\n' "$out" >&2
fi
n="$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+' | head -1 || true)"
n="${n:-0}"
echo "$n"
test "$rc" -eq 0 && test "$n" -eq 12
