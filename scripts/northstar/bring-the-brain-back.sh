#!/usr/bin/env bash
# Northstar for bring-the-brain-back (docs/prd/bring-the-brain-back.md).
#
# Prints one number on stdout: how many of the feature's nine recovery
# guarantees hold on this tree. Exits 0 only when the count equals the target
# (9). Each failed leg is named on stderr so a red metric can be diagnosed.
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
list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" ||
  printf 'bring-the-brain-back northstar: cargo test --list failed, so none of the three rust legs ran\n' >&2

for t in \
  supervisor::tests::the_panel_hears_the_brain_leave_and_return \
  supervisor::tests::the_announcement_names_the_events_the_panel_listens_for \
  supervisor::tests::a_restart_after_giving_up_supervises_again; do
  if printf '%s\n' "$list" | grep -qx "$t: test" &&
    out="$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null)" &&
    printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then
    n=$((n + 1))
  else
    printf 'bring-the-brain-back northstar leg failed: %s\n' "$t" >&2
  fi
done

# Extract one named Playwright test block from a spec: from its `test("…"`
# line to the next top-level `test(`. Scoping the greps to the block keeps a
# matcher in some unrelated test from satisfying a leg.
block() {
  local file="$1" name="$2"
  awk -v needle="test(\"$name\"" '
    !found && index($0, needle) == 1 { found = 1; print; next }
    found && /^test\(/ { exit }
    found { print }
  ' "$file"
}

has() {
  printf '%s\n' "$1" | grep -qF -- "$2"
}

sp=shell/ui/e2e/resting.spec.ts
ak=shell/ui/e2e/resting-ask.spec.ts

coming="$(block "$sp" "the coming-back phase keeps the answer and holds the action disabled")"
stopped="$(block "$sp" "the stopped phase says so and its action asks the shell for a restart")"
if has "$coming" "Ruoxi is resting — the assistant core is coming back." &&
  has "$coming" "toBeDisabled()" &&
  has "$coming" "toBeVisible()" &&
  has "$stopped" "Ruoxi is resting — the assistant core is not running." &&
  has "$stopped" "toBeEnabled()" &&
  has "$stopped" "brain_restart"; then
  n=$((n + 1))
else
  printf 'bring-the-brain-back northstar leg failed: resting banner phases\n' >&2
fi

spent="$(block "$sp" "the spent-budget panel's own banner asks the shell for a restart")"
if has "$spent" "brain_restart" && has "$spent" "toBeEnabled()"; then
  n=$((n + 1))
else
  printf 'bring-the-brain-back northstar leg failed: spent-budget banner action\n' >&2
fi

refused="$(block "$ak" "a refused ask rests the panel, and Retry asks for a restart")"
if has "$refused" "brain_restart" &&
  has "$refused" 'not.toContain("session_ask")' &&
  has "$refused" '[data-resting-phase="stopped"]'; then
  n=$((n + 1))
else
  printf 'bring-the-brain-back northstar leg failed: refused ask and Retry\n' >&2
fi

retry="$(block "$ak" "a Retry while a restart is already scheduled sends nothing")"
if has "$retry" 'not.toContain("brain_restart")' &&
  has "$retry" 'not.toContain("session_ask")' &&
  has "$retry" '[data-resting-phase="restarting"]'; then
  n=$((n + 1))
else
  printf 'bring-the-brain-back northstar leg failed: Retry while restarting\n' >&2
fi

prose="$(block "$ak" "an error that only contains the refusal keeps the model's banner")"
if has "$prose" "brain offline, but the request was never queued" &&
  has "$prose" '[data-resting-phase]' &&
  has "$prose" "toHaveCount(0)"; then
  n=$((n + 1))
else
  printf 'bring-the-brain-back northstar leg failed: model banner on prose refusal\n' >&2
fi

image="docs/evidence/2026-12-11/bring-the-brain-back/ui-resting-banner.png"
if test -s "$image"; then
  n=$((n + 1))
else
  printf 'bring-the-brain-back northstar leg failed: ui-resting-banner.png\n' >&2
fi

echo "$n"
test "$n" -eq 9
