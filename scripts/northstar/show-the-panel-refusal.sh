#!/usr/bin/env bash
# Northstar for show-the-panel-refusal
# (docs/prd/show-the-panel-refusal.md).
#
# Prints one number on stdout: how many of the feature's four shipped
# guarantees hold — a non-empty `panel:error` message is painted verbatim in
# the error banner, an absent or blank payload falls back to the generic
# sentence, a new ask or terminal event clears a stale message while abort and
# link refusals stay out of the error banner, and the committed panel evidence
# image exists and is non-empty. Exits 0 only at the target (4); exit 1 is a
# real below-target count; exit 2 is an infrastructure failure whose echoed 0
# must never be recorded as a measurement. Diagnostics stay on stderr.
set -uo pipefail

northstar_slug="show-the-panel-refusal"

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
# the local pnpm store when a fresh worktree does not have it yet.
# Exit 2 marks an infrastructure failure (dependencies or browser unavailable)
# so it is never mistaken for a below-target refusal count (exit 1).
infra_fail() {
  printf 'show-the-panel-refusal northstar: %s\n' "$1" >&2
  echo 0
  exit 2
}

if [ ! -d shell/ui/node_modules ]; then
  # Run pnpm inside a subshell after cd, the same convention ui_run uses, so
  # the working directory is unambiguous for pnpm and the binaries it spawns.
  if ! (cd shell/ui && pnpm install --offline --frozen-lockfile) >&2; then
    printf 'show-the-panel-refusal northstar: offline pnpm install failed, retrying with registry\n' >&2
    (cd shell/ui && pnpm install --frozen-lockfile) >&2 ||
      infra_fail "pnpm install failed"
  fi
fi

# pnpm blocks dependency postinstall scripts by default, so a fresh install may
# not carry the Chromium binary Playwright needs. Install it when absent; this
# is a no-op when the browser is already in the local cache.
if ! (cd shell/ui && pnpm exec playwright install chromium) >&2; then
  infra_fail "pnpm exec playwright install chromium failed"
fi

ui_run() {
  local pattern="$1" label="$2"
  local out status
  out="$(cd shell/ui && pnpm exec playwright test tests/panel-error-message.spec.ts --reporter=list --grep "$pattern" 2>&1)"
  status=$?
  if [ "$status" -eq 0 ] && printf '%s\n' "$out" | grep -Eq '[^0-9]1 passed'; then
    n=$((n + 1))
  else
    printf '%s northstar leg failed: %s\n%s\n' "$northstar_slug" "$label" "$out" >&2
  fi
}

ui_run "shows the shell's refusal sentence" \
  "a non-empty refusal is painted verbatim in the error banner"

ui_run "falls back to the generic sentence" \
  "an absent or blank payload falls back to the generic sentence"

ui_run "clears a stale refusal and keeps abort and link refusals out" \
  "a new ask or terminal event clears a stale message while abort and link refusals stay out"

# Read the image link from the PRD itself and check that file, so a re-capture
# into a new dated directory is measured instead of demanding the newest file.
prd="docs/prd/$northstar_slug.md"
image="$(
  grep -oE '\]\(((\./)?docs/evidence/[^)]*show-the-panel-refusal/ui-panel-error\.png)\)' "$prd" 2>/dev/null |
    sed -E 's/^\]\((.*)\)$/\1/' |
    tail -n 1
)"
if [ -n "$image" ] && [ -f "$image" ] && [ -s "$image" ]; then
  n=$((n + 1))
else
  printf '%s northstar leg failed: PRD does not carry a non-empty panel evidence image link (%s)\n' \
    "$northstar_slug" "${image:-no link}" >&2
fi

echo "$n"
test "$n" -eq 4
