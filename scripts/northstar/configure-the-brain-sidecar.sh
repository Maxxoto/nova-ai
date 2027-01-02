#!/usr/bin/env bash
# Northstar for configure-the-brain-sidecar
# (docs/prd/configure-the-brain-sidecar.md).
#
# Prints one number on stdout: how many of the feature's four shipped
# guarantees hold — the Settings Brain rows render saved command/arguments and
# save or refuse honestly, invalid commands are refused with the saved profile
# unchanged, a changed valid config requests one brain recycle while an
# unchanged one requests none, and the shipping Settings evidence image exists.
# Exits 0 only when the count equals the target (4); diagnostics stay on stderr.
set -uo pipefail

# shellcheck source=scripts/northstar/lib.sh
. "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

northstar_slug="configure-the-brain-sidecar"

root="$(git rev-parse --show-toplevel)" || {
  echo 0
  exit 1
}
cd "$root" || {
  echo 0
  exit 1
}

n=0

# The GUI leg drives the shipping Settings window through Playwright, which
# lives in shell/ui's gitignored node_modules. Exit 2 marks an infrastructure
# failure so it is never mistaken for a below-target count (exit 1).
infra_fail() {
  printf '%s northstar: %s\n' "$northstar_slug" "$1" >&2
  echo 0
  exit 2
}

if [ ! -d shell/ui/node_modules ]; then
  if ! (cd shell/ui && pnpm install --offline --frozen-lockfile) >&2; then
    printf '%s northstar: offline pnpm install failed, retrying with registry\n' "$northstar_slug" >&2
    (cd shell/ui && pnpm install --frozen-lockfile) >&2 ||
      infra_fail "pnpm install failed"
  fi
fi

if ! (cd shell/ui && pnpm exec playwright install chromium) >&2; then
  infra_fail "pnpm exec playwright install chromium failed"
fi

ui_out="$(cd shell/ui && pnpm exec playwright test tests/sidecar-settings.spec.ts \
  --reporter=list --grep "the Brain section saves or refuses the sidecar command" 2>&1)"
ui_status=$?
if [ "$ui_status" -eq 0 ] && printf '%s\n' "$ui_out" | grep -Eq '[^0-9]1 passed'; then
  n=$((n + 1))
else
  printf '%s northstar leg failed: the Settings Brain rows render saved command/arguments and save or refuse honestly\n%s\n' \
    "$northstar_slug" "$ui_out" >&2
fi

list="$(cd shell/src-tauri && cargo test --lib -- --list 2>&1)" || {
  printf '%s northstar: cargo test --list failed, so no rust leg ran\n' "$northstar_slug" >&2
  printf '%s\n' "$list" >&2
  list=""
}

northstar_rust_leg settings::tests::sidecar_config_validation_refuses_bad_commands_and_keeps_saved_profile \
  "invalid commands are refused with the saved profile unchanged"

northstar_rust_leg settings::tests::sidecar_config_save_recycles_brain_only_on_change \
  "a changed valid config requests one brain recycle while an unchanged one requests none"

# Read the image link from the PRD itself and check that file, so a re-capture
# into a new dated directory is measured instead of demanding the newest file.
prd="docs/prd/configure-the-brain-sidecar.md"
image="$(
  grep -oE '\]\(((\./)?docs/evidence/[^)]*configure-the-brain-sidecar/[^)]*\.png)\)' "$prd" 2>/dev/null |
    sed -E 's/^\]\((.*)\)$/\1/' |
    tail -n 1
)"
if [ -n "$image" ] && [ -f "$image" ] && [ -s "$image" ]; then
  n=$((n + 1))
else
  printf '%s northstar leg failed: PRD does not carry a non-empty Settings evidence image link (%s)\n' \
    "$northstar_slug" "${image:-no link}" >&2
fi

echo "$n"
test "$n" -eq 4
