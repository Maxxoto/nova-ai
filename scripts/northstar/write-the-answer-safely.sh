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

rust_test() {
  local t="$1"
  if ! printf '%s\n' "$list" | grep -qx "$t: test"; then
    printf 'write-the-answer-safely northstar leg failed: %s is not in the test list\n' "$t" >&2
    return 1
  fi
  local out
  if out="$(cd shell/src-tauri && cargo test --lib --quiet "$t" -- --exact 2>&1)" &&
    printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then
    return 0
  fi
  printf 'write-the-answer-safely northstar leg failed: %s\n%s\n' "$t" "$out" >&2
  return 1
}

if rust_test ptt::tests::chord_keystroke_is_consumed_before_the_target; then
  n=$((n + 1))
else
  printf 'write-the-answer-safely northstar leg failed: the configured PTT chord is consumed before the target app\n' >&2
fi

if rust_test panel::tests::panel_click_never_activates_or_steals_focus; then
  n=$((n + 1))
else
  printf 'write-the-answer-safely northstar leg failed: clicking or dragging the panel never activates Ruoxi or changes focus\n' >&2
fi

if rust_test insert::tests::insert_refuses_when_target_text_did_not_change; then
  n=$((n + 1))
else
  printf 'write-the-answer-safely northstar leg failed: an insertion is confirmed by a changed target text snapshot or refused without recording\n' >&2
fi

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
