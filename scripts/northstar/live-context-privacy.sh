#!/usr/bin/env bash
# Northstar for live-context-privacy
# (docs/prd/live-context-privacy.md).
#
# Prints one number on stdout: how many of the feature's three shipped
# guarantees hold — OS chrome and overlay windows are never eligible
# live-context candidates, an off-list change purges matching held frames
# immediately, and an ask snapshot never attaches frames from an off-listed
# app. Exits 0 only at the target (3); diagnostics stay on stderr.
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
  printf 'live-context-privacy northstar: cargo test --list failed, so no rust leg ran\n' >&2
  printf '%s\n' "$list" >&2
  list=""
}

rust_test() {
  local t="$1"
  if ! printf '%s\n' "$list" | grep -qx "$t: test"; then
    printf 'live-context-privacy northstar leg failed: %s is not in the test list\n' "$t" >&2
    return 1
  fi
  local out
  if out="$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>&1)" &&
    printf '%s\n' "$out" | grep -q ' 1 passed; 0 failed'; then
    return 0
  fi
  printf 'live-context-privacy northstar leg failed: %s\n%s\n' "$t" "$out" >&2
  return 1
}

if rust_test capture::tests::overlay_windows_are_not_candidate_windows; then
  n=$((n + 1))
else
  printf 'live-context-privacy northstar leg failed: OS chrome and overlays are never candidates\n' >&2
fi

if rust_test live_context::tests::off_list_change_purges_held_frames; then
  n=$((n + 1))
else
  printf 'live-context-privacy northstar leg failed: an off-list change purges held frames\n' >&2
fi

if rust_test live_context::tests::ask_snapshot_drops_off_listed_frames; then
  n=$((n + 1))
else
  printf 'live-context-privacy northstar leg failed: an ask snapshot drops off-listed frames\n' >&2
fi

echo "$n"
test "$n" -eq 3
