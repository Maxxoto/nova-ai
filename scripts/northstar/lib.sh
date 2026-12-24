#!/usr/bin/env bash
# Shared helpers for the northstar scripts under scripts/northstar/.
#
# Source after `set -uo pipefail`, then set `northstar_slug` (the feature slug
# used in diagnostics) and `list` (the output of `cargo test --lib -- --list`).
# Every leg passes a full `module::tests::name` path and cargo runs it with
# `--exact`, so one leg can neither drift into a substring match nor ride on
# another test's pass (PR #331 review finding 5). Helpers print diagnostics
# only on stderr; stdout stays the single numeric northstar metric.

northstar_rust_test() {
  local t="$1"
  if ! printf '%s\n' "$list" | grep -qx "$t: test"; then
    printf '%s northstar leg failed: %s is not in the test list\n' "$northstar_slug" "$t" >&2
    return 1
  fi
  local out
  if out="$(cd shell/src-tauri && cargo test --lib --quiet "$t" -- --exact 2>&1)" &&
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
