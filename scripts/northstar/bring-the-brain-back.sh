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
if ! list="$(cd shell/src-tauri && cargo test --lib -- --list 2>&1)"; then
  printf 'bring-the-brain-back northstar: cargo test --list failed, so none of the three rust legs ran\n' >&2
  printf '%s\n' "$list" >&2
  list=""
fi

for t in \
  supervisor::tests::the_panel_hears_the_brain_leave_and_return \
  supervisor::tests::the_announcement_names_the_events_the_panel_listens_for \
  supervisor::tests::a_restart_after_giving_up_supervises_again; do
  if grep -qx "$t: test" <<<"$list"; then
    if out="$(cd shell/src-tauri && cargo test --lib --quiet "$t" -- --exact 2>&1)" &&
      grep -q 'test result: ok\. 1 passed; 0 failed' <<<"$out"; then
      n=$((n + 1))
      continue
    fi
    printf 'bring-the-brain-back northstar leg failed: %s\n' "$t" >&2
    printf '%s\n' "$out" >&2
  else
    printf 'bring-the-brain-back northstar leg failed: %s (not listed)\n' "$t" >&2
  fi
done

# The shipped UI must still type-check before any UI leg can count: a
# regression in App.tsx, ResultPanel or AnswerStream has to lower the metric
# instead of leaving it green on the spec text alone.
ui_compiles=0
if tc="$(pnpm --dir shell/ui exec tsc --noEmit 2>&1)"; then
  ui_compiles=1
else
  printf 'bring-the-brain-back northstar: shell/ui type-check failed, so none of the five UI legs count\n' >&2
  printf '%s\n' "$tc" >&2
fi

# Extract one named Playwright test block from a spec: from its `test("…"` (or
# `test('…')`) line at any indentation to the next test declaration. Scoping
# the greps to the block keeps a matcher in some unrelated test from
# satisfying a leg, and an indented describe suite cannot swallow the next
# test into this one.
block() {
  local file="$1" name="$2"
  awk -v needle_dq="test(\"$name\"" -v needle_sq="test('$name'" '
    function is_test(line) {
      return line ~ /^[[:space:]]*test[[:space:]]*[.(]/
    }
    !found && is_test($0) && (index($0, needle_dq) || index($0, needle_sq)) {
      found = 1; print; next
    }
    found && is_test($0) { exit }
    found { print }
  ' "$file"
}

has() {
  grep -qF -- "$2" <<<"$1"
}

# Match a stable token only on a non-comment source line, so a commented-out
# copy of the wiring does not satisfy a pin.
file_has() {
  awk -v needle="$2" '
    {
      line = $0
      sub(/\/\/.*$/, "", line)
      if (line ~ /^[[:space:]]*\/\*/) next
      if (line ~ /^[[:space:]]*\*/) next
      if (index(line, needle)) found = 1
    }
    END { exit(found ? 0 : 1) }
  ' "$1"
}

sp=shell/ui/e2e/resting.spec.ts
ak=shell/ui/e2e/resting-ask.spec.ts
app=shell/ui/src/App.tsx
result=shell/ui/src/components/panel/ResultPanel.tsx
stream=shell/ui/src/components/panel/AnswerStream.tsx
panel=shell/ui/src/components/panel/PanelBanner.tsx

coming="$(block "$sp" "the coming-back phase keeps the answer and holds the action disabled")"
stopped="$(block "$sp" "the stopped phase says so and its action asks the shell for a restart")"
if [ "$ui_compiles" -eq 1 ] &&
  has "$coming" "Ruoxi is resting — the assistant core is coming back." &&
  has "$coming" "toBeDisabled()" &&
  has "$coming" "toBeVisible()" &&
  has "$stopped" "Ruoxi is resting — the assistant core is not running." &&
  has "$stopped" "toBeEnabled()" &&
  has "$stopped" "brain_restart" &&
  file_has "$app" 'listenTauri' &&
  file_has "$app" '"panel:resting"' &&
  file_has "$app" 'setLiveResting(phase)' &&
  file_has "$app" 'onRestartBrain={' &&
  file_has "$app" 'invokeTauri("brain_restart")' &&
  file_has "$result" 'kind="degraded"' &&
  file_has "$result" 'phase={resting}' &&
  file_has "$result" 'onAction={onRestartBrain}' &&
  file_has "$panel" 'data-resting-phase' &&
  file_has "$panel" 'props.phase === "stopped"' &&
  file_has "$panel" 'props.onAction !== undefined'; then
  n=$((n + 1))
else
  printf 'bring-the-brain-back northstar leg failed: resting banner phases\n' >&2
fi

spent="$(block "$sp" "the spent-budget panel's own banner asks the shell for a restart")"
if [ "$ui_compiles" -eq 1 ] &&
  has "$spent" "brain_restart" &&
  has "$spent" "toBeEnabled()" &&
  file_has "$stream" 'kind="degraded"' &&
  file_has "$stream" 'phase="stopped"' &&
  file_has "$stream" 'onAction={onRestartBrain}' &&
  file_has "$result" 'onRestartBrain={onRestartBrain}'; then
  n=$((n + 1))
else
  printf 'bring-the-brain-back northstar leg failed: spent-budget banner action\n' >&2
fi

refused="$(block "$ak" "a refused ask rests the panel, and Retry asks for a restart")"
if [ "$ui_compiles" -eq 1 ] &&
  has "$refused" "brain_restart" &&
  has "$refused" 'not.toContain("session_ask")' &&
  has "$refused" '[data-resting-phase="stopped"]' &&
  file_has "$app" 'liveResting === "stopped"' &&
  file_has "$app" 'invokeTauri("brain_restart")' &&
  file_has "$app" 'prev ?? "stopped"'; then
  n=$((n + 1))
else
  printf 'bring-the-brain-back northstar leg failed: refused ask and Retry\n' >&2
fi

retry="$(block "$ak" "a Retry while a restart is already scheduled sends nothing")"
if [ "$ui_compiles" -eq 1 ] &&
  has "$retry" 'not.toContain("brain_restart")' &&
  has "$retry" 'not.toContain("session_ask")' &&
  has "$retry" '[data-resting-phase="restarting"]' &&
  file_has "$app" 'if (liveResting) {' &&
  file_has "$app" 'liveResting === "stopped"'; then
  n=$((n + 1))
else
  printf 'bring-the-brain-back northstar leg failed: Retry while restarting\n' >&2
fi

prose="$(block "$ak" "an error that only contains the refusal keeps the model's banner")"
if [ "$ui_compiles" -eq 1 ] &&
  has "$prose" "brain offline, but the request was never queued" &&
  has "$prose" '[data-resting-phase]' &&
  has "$prose" "toHaveCount(0)" &&
  file_has "$app" 'const LINK_REFUSAL = "brain offline"' &&
  file_has "$app" 'text.trim().toLowerCase() === LINK_REFUSAL'; then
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
