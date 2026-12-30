#!/usr/bin/env bash
# Northstar for pan-a-zoomed-capture (docs/prd/pan-a-zoomed-capture.md).
#
# Prints one number on stdout: how many of the feature's three shipped
# guarantees hold — a primary-button pointer drag pans an overflowing zoomed
# capture in both axes, plain wheel still steps the zoom without moving the
# scroll offsets while the frame overflows, and the committed screenshot
# docs/evidence/2026-12-24/pan-a-zoomed-capture/ui-zoom-pan.png exists and is
# non-empty. Exits 0 only at the target (3); diagnostics stay on stderr.
set -uo pipefail

northstar_slug="pan-a-zoomed-capture"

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
# the local pnpm store when a fresh checkout does not have it yet.
if [ ! -d shell/ui/node_modules ]; then
  pnpm --dir shell/ui install --offline --frozen-lockfile >&2 ||
    printf 'pan-a-zoomed-capture northstar: offline pnpm install failed\n' >&2
fi

ui_test() {
  local name="$1"
  local out
  if out="$(cd shell/ui && pnpm exec playwright test tests/zoom.spec.ts -g "$name" 2>&1)" &&
    printf '%s\n' "$out" | grep -qF "$name" &&
    printf '%s\n' "$out" | grep -q ' 1 passed'; then
    return 0
  fi
  printf 'pan-a-zoomed-capture northstar leg failed: playwright "%s"\n%s\n' "$name" "$out" >&2
  return 1
}

if ui_test "drag pans a zoomed capture"; then
  n=$((n + 1))
else
  printf 'pan-a-zoomed-capture northstar leg failed: pointer drag pans the overflowing stage\n' >&2
fi

if ui_test "wheel still zooms without panning"; then
  n=$((n + 1))
else
  printf 'pan-a-zoomed-capture northstar leg failed: plain wheel still steps zoom and keeps offsets\n' >&2
fi

image="docs/evidence/2026-12-24/pan-a-zoomed-capture/ui-zoom-pan.png"
if [ -s "$image" ]; then
  n=$((n + 1))
else
  printf 'pan-a-zoomed-capture northstar leg failed: %s is missing or empty\n' "$image" >&2
fi

echo "$n"
test "$n" -eq 3
