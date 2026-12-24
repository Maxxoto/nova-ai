#!/usr/bin/env bash
# Northstar for write-the-answer-safely
# (docs/prd/write-the-answer-safely.md).
#
# Prints one number on stdout: how many of the feature's four shipped safety
# guarantees hold — the configured PTT chord is consumed before the target app,
# clicking or dragging the panel never activates Ruoxi or changes focus, an
# insertion is confirmed by a changed target text snapshot or refused without
# recording, and the committed image shows the refusal beside the untouched
# target. Exits 0 only at the target (4); diagnostics stay on stderr.
set -uo pipefail

# shellcheck source=scripts/northstar/lib.sh
. "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

northstar_slug="write-the-answer-safely"
northstar_exact=1

root="$(git rev-parse --show-toplevel)" || {
  printf 'write-the-answer-safely northstar: not inside a git checkout\n' >&2
  echo 0
  exit 1
}
cd "$root" || {
  printf 'write-the-answer-safely northstar: cannot enter %s\n' "$root" >&2
  echo 0
  exit 1
}

n=0

list="$(cd shell/src-tauri && cargo test --lib -- --list 2>&1)" || {
  printf 'write-the-answer-safely northstar: cargo test --list failed, so no rust leg ran\n' >&2
  printf '%s\n' "$list" >&2
  list=""
}

northstar_rust_leg ptt::tests::chord_keystroke_is_consumed_before_the_target \
  "the configured PTT chord is consumed before the target app"

northstar_rust_leg panel::tests::panel_click_never_activates_or_steals_focus \
  "clicking or dragging the panel never activates Ruoxi or changes focus"

northstar_rust_leg insert::tests::insert_refuses_when_target_text_did_not_change \
  "an insertion is confirmed by a changed target text snapshot or refused without recording"

# Read the image link from the PRD itself and check that file, so a re-capture
# into a new dated directory is measured instead of demanding the newest file.
prd="docs/prd/write-the-answer-safely.md"
image="$(
  grep -oE '\]\(((\./)?docs/evidence/[^)]*write-the-answer-safely/ui-safe-insert\.png)\)' "$prd" 2>/dev/null |
    sed -E 's/^\]\((.*)\)$/\1/' |
    tail -n 1
)"
if [ -n "$image" ] && [ -f "$image" ] && [ -s "$image" ]; then
  n=$((n + 1))
else
  printf 'write-the-answer-safely northstar leg failed: PRD does not carry a non-empty refusal image link (%s)\n' "${image:-no link}" >&2
fi

echo "$n"
test "$n" -eq 4
