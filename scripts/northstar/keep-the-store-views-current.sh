#!/usr/bin/env bash
# Northstar for keep-the-store-views-current
# (docs/prd/keep-the-store-views-current.md).
#
# Prints one number on stdout: how many of the feature's three shipped
# guarantees hold — Settings Memory re-reads swept refs on focus, Timeline
# re-reads rows and store stats on focus and filter changes so counts and cards
# agree, and the committed capture shows the agreeing Timeline. Exits 0 only at
# the target (3); diagnostics stay on stderr.
set -uo pipefail

root="$(git rev-parse --show-toplevel)" || {
  printf 'keep-the-store-views-current northstar: not inside a git checkout\n' >&2
  echo 0
  exit 1
}
cd "$root" || {
  printf 'keep-the-store-views-current northstar: cannot enter %s\n' "$root" >&2
  echo 0
  exit 1
}

n=0

# Playwright lives in shell/ui's gitignored node_modules; install offline from
# the local pnpm store when a fresh checkout does not have it yet.
if [ ! -d shell/ui/node_modules ]; then
  if ! pnpm --dir shell/ui install --offline --frozen-lockfile >&2; then
    printf 'keep-the-store-views-current northstar: offline pnpm install failed, retrying with registry\n' >&2
    pnpm --dir shell/ui install --frozen-lockfile >&2 ||
      printf 'keep-the-store-views-current northstar: pnpm install failed\n' >&2
  fi
fi

ui_run() {
  local grep="$1" expected="$2" label="$3"
  local out status
  out="$(cd shell/ui && pnpm exec playwright test tests/store-views.spec.ts --grep "$grep" 2>&1)"
  status=$?
  if [ "$status" -eq 0 ] && printf '%s\n' "$out" | grep -q " $expected passed"; then
    n=$((n + 1))
  else
    printf 'keep-the-store-views-current northstar leg failed: %s\n%s\n' "$label" "$out" >&2
  fi
}

ui_run "Settings memory re-reads the swept refs when the window regains focus" 1 \
  "Settings Memory re-reads swept refs when the window regains focus"

ui_run "Timeline store views:" 2 \
  "Timeline re-reads rows and store stats on focus and filter changes"

# Read the image link from the PRD itself and check that file, so a re-capture
# into a new dated directory is measured instead of demanding the newest file.
prd="docs/prd/keep-the-store-views-current.md"
image="$(
  grep -oE '\]\(((\./)?docs/evidence/[^)]*keep-the-store-views-current/ui-store-views\.png)\)' "$prd" 2>/dev/null |
    sed -E 's/^\]\((.*)\)$/\1/' |
    tail -n 1
)"
if [ -n "$image" ] && [ -f "$image" ] && [ -s "$image" ]; then
  n=$((n + 1))
else
  printf 'keep-the-store-views-current northstar leg failed: PRD does not carry a non-empty Timeline image link (%s)\n' "${image:-no link}" >&2
fi

echo "$n"
test "$n" -eq 3
