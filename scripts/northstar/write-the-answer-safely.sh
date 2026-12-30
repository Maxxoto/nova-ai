#!/usr/bin/env bash
# Northstar for write-the-answer-safely
# (docs/prd/write-the-answer-safely.md).
#
# Prints one number on stdout: how many of the retired feature's three
# guarantees hold after the owner removed the in-place write path in #362 —
# the configured PTT chord is still consumed before the target app, clicking or
# dragging the panel still never makes Ruoxi key or main (the non-activating
# RuoxiPanel), and the removed write path stays gone (no insert.rs, no
# insert/undo commands, no panel Insert/Undo callbacks). Exits 0 only at the
# target (3); diagnostics stay on stderr.
set -uo pipefail

northstar_slug="write-the-answer-safely"

root="$(git rev-parse --show-toplevel)" || {
  printf '%s northstar: not inside a git checkout\n' "$northstar_slug" >&2
  echo 0
  exit 2
}
cd "$root" || {
  printf '%s northstar: cannot enter %s\n' "$northstar_slug" "$root" >&2
  echo 0
  exit 2
}

n=0

list="$(cd shell/src-tauri && cargo test --lib -- --list 2>&1)" || {
  printf '%s northstar: cargo test --list failed, so no rust leg ran\n' "$northstar_slug" >&2
  printf '%s\n' "$list" >&2
  echo 0
  exit 2
}
# shellcheck source=lib.sh
. scripts/northstar/lib.sh

northstar_rust_leg ptt::tests::chord_keystroke_is_consumed_before_the_target \
  "the configured PTT chord is consumed before the target app"
northstar_rust_leg panel::tests::panel_style_never_activates_or_steals_focus \
  "clicking or dragging the panel never activates Ruoxi or changes focus"

# The owner removed the in-place write path in #362; it must not creep back.
removed_path_absent() {
  if git ls-files --error-unmatch shell/src-tauri/src/insert.rs >/dev/null 2>&1; then
    printf '%s northstar leg failed: shell/src-tauri/src/insert.rs is back\n' "$northstar_slug" >&2
    return 1
  fi
  local matches status
  matches="$(git grep -n -E 'insert_answer|undo_insertion|panel_write_affordance|WriteAffordance|onInsert' -- shell/src-tauri/src shell/ui/src 2>&1)"
  status=$?
  if [ "$status" -eq 1 ] && [ -z "$matches" ]; then
    return 0
  fi
  if [ "$status" -gt 1 ]; then
    printf '%s northstar leg failed: git grep errored\n%s\n' "$northstar_slug" "$matches" >&2
  else
    printf '%s northstar leg failed: the removed write path is back\n%s\n' "$northstar_slug" "$matches" >&2
  fi
  return 1
}
if removed_path_absent; then
  n=$((n + 1))
else
  printf '%s northstar leg failed: the removed write path stays gone\n' "$northstar_slug" >&2
fi

echo "$n"
test "$n" -eq 3
