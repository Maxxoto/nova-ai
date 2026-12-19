#!/usr/bin/env bash
# Northstar for set-the-store-policy (docs/prd/set-the-store-policy.md).
#
# Prints one number on stdout: how many of the feature's six shipped outcomes
# hold — the Local store row's cap sentence, saving and refusing the cap, saving
# the Keep captures window, rendering stored out-of-list and zero windows (all
# executed by the Playwright harness in shell/ui/e2e/store-policy.spec.ts),
# plus the committed visual proof embedded in the PRD. Exits 0 only at the
# target (6). Build and test diagnostics stay in the leg-failure message on
# stderr.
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
# the local pnpm store when a fresh checkout does not have it yet. Its output is
# diagnostics, never the metric.
if [ ! -d shell/ui/node_modules ]; then
  pnpm --dir shell/ui install --offline --frozen-lockfile >&2 ||
    printf 'set-the-store-policy northstar: offline pnpm install failed\n' >&2
fi

out="$(pnpm --dir shell/ui exec playwright test e2e/store-policy.spec.ts 2>&1)"
ran=$?

# A test counts as passing only when the list reporter marked that exact named
# test ✓; a failed, skipped or missing test is named on stderr and leaves its
# leg open.
passed() {
  local name="$1"
  if printf '%s\n' "$out" | grep -F '✓' | grep -F "$name" >/dev/null; then
    return 0
  fi
  printf 'set-the-store-policy northstar leg test not passing: %s\n' "$name" >&2
  return 1
}

# 1. The Local store row states the cap beside the bytes, default and saved.
if passed "shows the cap the store trims to beside the bytes it holds" &&
  passed "draws the saved cap, not the default one" &&
  passed "draws the default cap for a profile that carries none"; then
  n=$((n + 1))
else
  printf 'set-the-store-policy northstar leg failed: cap stated beside the bytes\n' >&2
fi

# 2. A valid cap saves through set_settings unrounded, with the rest of the
#    profile intact.
if passed "persists the cap through set_settings"; then
  n=$((n + 1))
else
  printf 'set-the-store-policy northstar leg failed: valid cap saves through set_settings\n' >&2
fi

# 3. Caps normalize rewrites or the store cannot hold are refused unwritten.
if passed "refuses the caps normalize rewrites" &&
  passed "refuses a cap the store cannot hold"; then
  n=$((n + 1))
else
  printf 'set-the-store-policy northstar leg failed: unreadable caps refused\n' >&2
fi

# 4. Picking a Keep captures window persists it (Forever as null) and shows it.
if passed "persists the window through set_settings"; then
  n=$((n + 1))
else
  printf 'set-the-store-policy northstar leg failed: Keep captures window persists\n' >&2
fi

# 5. Out-of-list and zero windows render as stored without being newly offered.
if passed "shows a window outside the list" &&
  passed "shows the zero window without offering it"; then
  n=$((n + 1))
else
  printf 'set-the-store-policy northstar leg failed: stored out-of-list and zero windows\n' >&2
fi

# 6. The shipped Privacy section screenshot exists and the PRD embeds it.
image="docs/evidence/2026-12-11/set-the-store-policy/ui-store-policy.png"
if [ -s "$image" ] && grep -qF "]($image)" docs/prd/set-the-store-policy.md; then
  n=$((n + 1))
else
  printf 'set-the-store-policy northstar leg failed: PRD does not carry %s\n' "$image" >&2
fi

if [ "$ran" -ne 0 ]; then
  printf 'set-the-store-policy northstar: Playwright exited %s\n%s\n' "$ran" "$out" >&2
fi

echo "$n"
test "$n" -eq 6
