#!/usr/bin/env bash
# Northstar for offer-the-meeting-summary-switch
# (docs/prd/offer-the-meeting-summary-switch.md).
#
# Prints one number on stdout: how many of the feature's three shipped
# guarantees hold — the switch shows the saved value with an on default, a
# toggle persists through set_settings and rolls back a refused write with the
# shell's sentence, and the committed Settings image shows the switch in the
# Meetings section in both themes. Exits 0 only at the target (3); diagnostics
# stay on stderr.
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
# the local pnpm store when a fresh worktree does not have it yet. Its output is
# diagnostics, never the metric.
if [ ! -d shell/ui/node_modules ]; then
  pnpm --dir shell/ui install --offline --frozen-lockfile >&2 ||
    printf 'offer-the-meeting-summary-switch northstar: offline pnpm install failed\n' >&2
fi

ui_test() {
  local name="$1" out
  if out="$(cd shell/ui && pnpm exec playwright test tests/settings-controls.spec.ts --grep "$name" 2>&1)" &&
    printf '%s\n' "$out" | grep -q ' 1 passed'; then
    return 0
  fi
  printf 'offer-the-meeting-summary-switch northstar leg failed: playwright "%s"\n%s\n' "$name" "$out" >&2
  return 1
}

if ui_test "Meeting context summary shows the saved state and defaults on"; then
  n=$((n + 1))
else
  printf 'offer-the-meeting-summary-switch northstar leg failed: saved state and on default\n' >&2
fi

if ui_test "Meeting context summary persists its toggle and rolls back a refused write"; then
  n=$((n + 1))
else
  printf 'offer-the-meeting-summary-switch northstar leg failed: persist and roll back refusal\n' >&2
fi

image="$(find docs/evidence -path '*/offer-the-meeting-summary-switch/ui-meeting-summary.png' \
  -type f -size +0c 2>/dev/null | sort | tail -n 1)"
if [ -n "$image" ] && grep -qF "]($image)" docs/prd/offer-the-meeting-summary-switch.md; then
  n=$((n + 1))
else
  printf 'offer-the-meeting-summary-switch northstar leg failed: PRD does not carry a non-empty Settings image\n' >&2
fi

echo "$n"
test "$n" -eq 3
