#!/usr/bin/env bash
# Shared helpers for the northstar scripts under scripts/northstar/.
#
# Source after `set -uo pipefail`, then set `northstar_slug` (the feature slug
# used in diagnostics) and `list` (the output of `cargo test --lib -- --list`).
# Set `northstar_exact=1` when a test name is a prefix of another test and
# cargo needs `--exact`. Helpers print diagnostics only on stderr; stdout stays
# the single numeric northstar metric.

northstar_rust_test() {
  local t="$1"
  if ! printf '%s\n' "$list" | grep -qx "$t: test"; then
    printf '%s northstar leg failed: %s is not in the test list\n' "$northstar_slug" "$t" >&2
    return 1
  fi
  local out
  if [ "${northstar_exact:-0}" = 1 ]; then
    if out="$(cd shell/src-tauri && cargo test --lib --quiet "$t" -- --exact 2>&1)" &&
      printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then
      return 0
    fi
  elif out="$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>&1)" &&
    printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then
    return 0
  fi
  printf '%s northstar leg failed: %s\n%s\n' "$northstar_slug" "$t" "$out" >&2
  return 1
}

# Runs one rust-test leg, increments the caller's `n` on success, and on
# failure prints the leg's own description after the test diagnostics.
northstar_rust_leg() {
  local t="$1" what="${2:-}"
  if northstar_rust_test "$t"; then
    n=$((n + 1))
  elif [ -n "$what" ]; then
    printf '%s northstar leg failed: %s\n' "$northstar_slug" "$what" >&2
  fi
}
