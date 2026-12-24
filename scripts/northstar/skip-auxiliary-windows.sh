#!/usr/bin/env bash
# Northstar for skip-auxiliary-windows
# (docs/prd/skip-auxiliary-windows.md).
#
# Prints one number on stdout: how many of the feature's three shipped
# guarantees hold — the shared picker skips an untitled layer-0 auxiliary strip
# for its titled content window, the live-context pump holds the content window
# and refuses an auxiliary-only list, and the committed screenshot and repro
# manifest show the app naming the content window. Exits 0 only at the target
# (3); diagnostics stay on stderr.
set -uo pipefail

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
  printf 'skip-auxiliary-windows northstar: cargo test --list failed, so no rust leg ran\n' >&2
  printf '%s\n' "$list" >&2
  list=""
}

rust_test() {
  local t="$1"
  if ! printf '%s\n' "$list" | grep -qx "$t: test"; then
    printf 'skip-auxiliary-windows northstar leg failed: %s is not in the test list\n' "$t" >&2
    return 1
  fi
  local out
  if out="$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>&1)" &&
    printf '%s\n' "$out" | grep -q ' 1 passed; 0 failed'; then
    return 0
  fi
  printf 'skip-auxiliary-windows northstar leg failed: %s\n%s\n' "$t" "$out" >&2
  return 1
}

if rust_test capture::tests::auxiliary_layer0_windows_are_not_candidates; then
  n=$((n + 1))
else
  printf 'skip-auxiliary-windows northstar leg failed: the picker skips auxiliary layer-0 strips\n' >&2
fi

if rust_test live_context::tests::pump_skips_auxiliary_window_for_real_content_window; then
  n=$((n + 1))
else
  printf 'skip-auxiliary-windows northstar leg failed: the pump refuses an auxiliary-only list\n' >&2
fi

shot="docs/evidence/2026-12-24/skip-auxiliary-windows/ui-live-context-window.png"
manifest="docs/evidence/2026-12-24/skip-auxiliary-windows/ui-live-context-window.md"
if [ -s "$shot" ] &&
  [ -f "$manifest" ] &&
  grep -q '^## Reproduction steps$' "$manifest" &&
  grep -q '^## Window-server list$' "$manifest"; then
  n=$((n + 1))
else
  printf 'skip-auxiliary-windows northstar leg failed: the screenshot or its repro manifest is missing\n' >&2
fi

echo "$n"
test "$n" -eq 3
