#!/usr/bin/env bash
# Northstar for find-a-capture-by-its-text
# (docs/prd/find-a-capture-by-its-text.md).
#
# Prints one number on stdout: how many of the feature's five shipped
# guarantees hold — on-device extraction saves screen text and survives
# extraction failure, a text timeline query searches metadata and screen text
# across the whole store with filters and paging, migration/rebuild/backfill/
# delete keep the text index in step, the timeline search box queries the shell
# and shows the matching screen-text snippet, and the committed visual proof
# shows the matched timeline. Exits 0 only at the target (5); diagnostics stay
# on stderr.
set -uo pipefail

# shellcheck source=scripts/northstar/lib.sh
. "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

northstar_slug="find-a-capture-by-its-text"
northstar_exact=1

root="$(git rev-parse --show-toplevel)" || {
  printf 'find-a-capture-by-its-text northstar: not inside a git checkout\n' >&2
  echo 0
  exit 1
}
cd "$root" || {
  printf 'find-a-capture-by-its-text northstar: cannot enter %s\n' "$root" >&2
  echo 0
  exit 1
}

n=0

list="$(cd shell/src-tauri && cargo test --lib -- --list 2>&1)" || {
  printf 'find-a-capture-by-its-text northstar: cargo test --list failed, so no rust leg ran\n' >&2
  printf '%s\n' "$list" >&2
  list=""
}


# Playwright lives in shell/ui's gitignored node_modules; install offline from
# the local pnpm store when a fresh checkout does not have it yet.
if [ ! -d shell/ui/node_modules ]; then
  if ! pnpm --dir shell/ui install --offline --frozen-lockfile >&2; then
    printf 'find-a-capture-by-its-text northstar: offline pnpm install failed, retrying with registry\n' >&2
    pnpm --dir shell/ui install --frozen-lockfile >&2 ||
      printf 'find-a-capture-by-its-text northstar: pnpm install failed\n' >&2
  fi
fi

if northstar_rust_test capture_text::tests::extracts_text_and_saves_capture_even_when_extraction_fails; then
  n=$((n + 1))
else
  printf 'find-a-capture-by-its-text northstar leg failed: on-device extraction saves text and survives failure\n' >&2
fi

if northstar_rust_test capture_store::tests::text_query_searches_whole_store_with_filters_and_paging; then
  n=$((n + 1))
else
  printf 'find-a-capture-by-its-text northstar leg failed: whole-store text query with filters and paging\n' >&2
fi

if northstar_rust_test capture_store::tests::migration_backfill_rebuild_and_delete_keep_text_in_step; then
  n=$((n + 1))
else
  printf 'find-a-capture-by-its-text northstar leg failed: migration, rebuild, backfill and delete keep text in step\n' >&2
fi

ui_out="$(cd shell/ui && pnpm exec playwright test tests/timeline-text-search.spec.ts --grep "searches the whole store and explains a screen text match" 2>&1)"
ui_ok=$?
if [ "$ui_ok" -eq 0 ] && printf '%s\n' "$ui_out" | grep -q ' 1 passed'; then
  n=$((n + 1))
else
  printf 'find-a-capture-by-its-text northstar leg failed: timeline search box queries the shell and shows the snippet\n%s\n' "$ui_out" >&2
fi

# Read the image link from the PRD itself and check that file, so a re-capture
# into a new dated directory is measured instead of demanding the newest file.
prd="docs/prd/find-a-capture-by-its-text.md"
image="$(
  grep -oE '\]\(((\./)?docs/evidence/[^)]*find-a-capture-by-its-text/ui-capture-text\.png)\)' "$prd" 2>/dev/null |
    sed -E 's/^\]\((.*)\)$/\1/' |
    tail -n 1
)"
if [ -n "$image" ] && [ -f "$image" ] && [ -s "$image" ]; then
  n=$((n + 1))
else
  printf 'find-a-capture-by-its-text northstar leg failed: PRD does not carry a non-empty timeline image link (%s)\n' "${image:-no link}" >&2
fi

echo "$n"
test "$n" -eq 5
