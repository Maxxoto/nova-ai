#!/usr/bin/env bash
# Northstar for read-the-meeting-pill (docs/prd/read-the-meeting-pill.md).
#
# Prints one number on stdout: how many of the feature's three shipped
# guarantees hold — the pill formats the registered shortcut as Mac glyphs in
# its control, title and aria-label; a real 29-character Meet title fits at the
# shell's indicator window width; and the committed shipping evidence image
# exists. Exits 0 only at the target (3). Diagnostics stay on stderr.
set -uo pipefail

# shellcheck source=scripts/northstar/lib.sh
. "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

northstar_slug="read-the-meeting-pill"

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
# the local pnpm store when a fresh worktree does not have it yet. Its output is
# diagnostics, never the metric.
if [ ! -d shell/ui/node_modules ]; then
  pnpm --dir shell/ui install --offline --frozen-lockfile >&2 ||
    printf 'read-the-meeting-pill northstar: offline pnpm install failed\n' >&2
fi

ui_test() {
  local name="$1" out
  if out="$(cd shell/ui && pnpm exec playwright test tests/meeting-pill.spec.ts -g "$name" 2>&1)" &&
    grep -qF '✓' <<<"$out" &&
    grep -qF "$name" <<<"$out" &&
    grep -qE '(^|[^0-9])1 passed([^0-9]|$)' <<<"$out"; then
    return 0
  fi
  printf 'read-the-meeting-pill northstar leg failed: playwright "%s"\n%s\n' "$name" "$out" >&2
  return 1
}

# 1. Default and rebound shortcuts render as Mac glyphs in the control, title
#    and aria-label, with the default fallback when the shell reports none.
if ui_test "the pill renders the registered shortcut as Mac glyphs"; then
  n=$((n + 1))
else
  printf 'read-the-meeting-pill northstar leg failed: shortcut glyphs in kbd, title and aria-label\n' >&2
fi

# 2. A real 29-character Google Meet title fits at the shell indicator width
#    beside the elapsed clock and the full Stop control.
if ui_test "the pill shows a real meeting title at the shell window width"; then
  n=$((n + 1))
else
  printf 'read-the-meeting-pill northstar leg failed: real title fits at the indicator width\n' >&2
fi

# 3. The shipping pill evidence image exists and is referenced by the PRD.
image="docs/evidence/2026-12-24/read-the-meeting-pill/ui-meeting-pill.png"
if [ -s "$image" ] && grep -qF "]($image)" docs/prd/read-the-meeting-pill.md; then
  n=$((n + 1))
else
  printf 'read-the-meeting-pill northstar leg failed: PRD does not carry %s\n' "$image" >&2
fi

echo "$n"
test "$n" -eq 3
