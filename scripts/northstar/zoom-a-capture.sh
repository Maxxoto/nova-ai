#!/usr/bin/env bash
# Northstar for zoom-a-capture (docs/prd/zoom-a-capture.md).
#
# Prints one number on stdout: how many of the feature's six shipped checks
# hold — five behavioural guarantees (the Rust commands and the four Playwright
# tests in shell/ui/tests/zoom.spec.ts, actually executed) plus the committed
# visual proof referenced by the PRD. Exits 0 only at the target (6). Build
# and test diagnostics stay in the leg-failure message on stderr.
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

# Playwright lives in shell/ui's gitignored node_modules; install offline from
# the local pnpm store when a fresh worktree does not have it yet. Its output
# is diagnostics, never the metric.
if [ ! -d shell/ui/node_modules ]; then
  pnpm --dir shell/ui install --offline --frozen-lockfile >&2 ||
    printf 'zoom-a-capture northstar: offline pnpm install failed\n' >&2
fi

list="$(cd shell/src-tauri && cargo test --lib -- --list 2>&1)" || {
  printf 'zoom-a-capture northstar: cargo test --list failed, so no rust leg ran\n' >&2
  printf '%s\n' "$list" >&2
  list=""
}

rust_test() {
  local t="$1"
  if ! printf '%s\n' "$list" | grep -qx "$t: test"; then
    printf 'zoom-a-capture northstar leg failed: %s is not in the test list\n' "$t" >&2
    return 1
  fi
  local out
  if out="$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>&1)" &&
    printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then
    return 0
  fi
  printf 'zoom-a-capture northstar leg failed: %s\n%s\n' "$t" "$out" >&2
  return 1
}

ui_test() {
  local name="$1"
  local out
  if out="$(cd shell/ui && pnpm exec playwright test tests/zoom.spec.ts -g "$name" 2>&1)" &&
    printf '%s\n' "$out" | grep -qF "$name" &&
    printf '%s\n' "$out" | grep -q '1 passed'; then
    return 0
  fi
  printf 'zoom-a-capture northstar leg failed: playwright "%s"\n%s\n' "$name" "$out" >&2
  return 1
}

if rust_test timeline::tests::capture_original_serves_the_stored_bytes_and_refuses_escape; then
  n=$((n + 1))
else
  printf 'zoom-a-capture northstar leg failed: stored bytes served and escape refused\n' >&2
fi

if ui_test "zoom steps and resets"; then
  n=$((n + 1))
else
  printf 'zoom-a-capture northstar leg failed: fit, 1x-8x zoom and reset\n' >&2
fi

if ui_test "arrow keys move within the day"; then
  n=$((n + 1))
else
  printf 'zoom-a-capture northstar leg failed: arrows walk day, Esc closes\n' >&2
fi

if rust_test timeline::tests::timeline_row_carries_what_the_viewer_shows &&
  ui_test "shows the row metadata and offers reveal"; then
  n=$((n + 1))
else
  printf 'zoom-a-capture northstar leg failed: metadata row and Reveal in Finder\n' >&2
fi

if rust_test capture_store::tests::delete_one_forgets_only_the_named_capture &&
  ui_test "delete from the viewer runs the same confirm"; then
  n=$((n + 1))
else
  printf 'zoom-a-capture northstar leg failed: delete through typed confirm and close\n' >&2
fi

image="docs/evidence/2026-12-10/zoom-a-capture/ui-viewer.png"
if [ -s "$image" ] && grep -qF "]($image)" docs/prd/zoom-a-capture.md; then
  n=$((n + 1))
else
  printf 'zoom-a-capture northstar leg failed: PRD does not carry %s\n' "$image" >&2
fi

echo "$n"
test "$n" -eq 6
