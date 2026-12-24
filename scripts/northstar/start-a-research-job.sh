#!/usr/bin/env bash
# Northstar for start-a-research-job (docs/prd/start-a-research-job.md).
#
# Prints one number on stdout: how many of the feature's three end-to-end
# guarantees hold — the tray offers a working Research… entry that opens a
# focused question window, submitting a typed question sends research.start
# and shows the panel while a blank question is refused and Esc cancels
# without starting, and the committed capture shows the question window.
# Exits 0 only at the target (3); diagnostics stay on stderr.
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

list="$(cd shell/src-tauri && cargo test --lib -- --list 2>&1)" || {
  printf 'start-a-research-job northstar: cargo test --list failed, so no rust leg ran\n' >&2
  printf '%s\n' "$list" >&2
  list=""
}

rust_test() {
  local t="$1"
  if ! printf '%s\n' "$list" | grep -qx "$t: test"; then
    printf 'start-a-research-job northstar leg failed: %s is not in the test list\n' "$t" >&2
    return 1
  fi
  local out
  if out="$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>&1)" &&
    printf '%s\n' "$out" | grep -q ' 1 passed; 0 failed'; then
    return 0
  fi
  printf 'start-a-research-job northstar leg failed: %s\n%s\n' "$t" "$out" >&2
  return 1
}

# Leg 1: the tray offers a working Research… entry that opens a focused
# question window.
if rust_test research::tests::the_tray_offers_a_research_entry_point; then
  n=$((n + 1))
else
  printf 'start-a-research-job northstar leg failed: the tray entry point\n' >&2
fi

# Leg 2: submitting a typed question sends research.start and shows the panel
# while a blank question is refused and Esc cancels without starting.
leg2=1
if ! rust_test research::tests::starting_research_hides_the_question_window_and_shows_the_panel; then
  leg2=0
fi
ui_out="$(pnpm --dir shell/ui exec playwright test tests/research-window.spec.ts 2>&1)" || leg2=0
if ! printf '%s\n' "$ui_out" | grep -q '3 passed'; then
  leg2=0
  printf 'start-a-research-job northstar leg failed: the question window Playwright spec\n%s\n' "$ui_out" >&2
fi
if [ "$leg2" -eq 1 ]; then
  n=$((n + 1))
else
  printf 'start-a-research-job northstar leg failed: submit/refuse/cancel end to end\n' >&2
fi

# Leg 3: the committed capture shows the question window and the PRD embeds it.
image="docs/evidence/2026-12-24/start-a-research-job/ui-research-question.png"
if [ -s "$image" ] &&
  git ls-files --error-unmatch "$image" >/dev/null 2>&1 &&
  grep -qF "]($image)" docs/prd/start-a-research-job.md; then
  n=$((n + 1))
else
  printf 'start-a-research-job northstar leg failed: PRD does not carry the committed capture %s\n' "$image" >&2
fi

echo "$n"
test "$n" -eq 3
