#!/usr/bin/env bash
# Northstar for make-the-answer-length-count
# (docs/prd/make-the-answer-length-count.md).
#
# Prints one number on stdout: how many of the feature's six shipped checks
# hold. Exits 0 only at the target (6). Diagnostics stay on stderr.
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
# the local pnpm store when a fresh worktree does not have it yet. Its output is
# diagnostics, never the metric.
if [ ! -d shell/ui/node_modules ]; then
  pnpm --dir shell/ui install --offline --frozen-lockfile >&2 ||
    printf 'make-the-answer-length-count northstar: offline pnpm install failed\n' >&2
fi

list="$(cd shell/src-tauri && cargo test --lib -- --list 2>&1)" || {
  printf 'make-the-answer-length-count northstar: cargo test --list failed, so no rust leg ran\n' >&2
  printf '%s\n' "$list" >&2
  list=""
}

rust_test() {
  local t="$1"
  if ! grep -qx "$t: test" <<<"$list"; then
    printf 'make-the-answer-length-count northstar leg failed: %s is not in the test list\n' "$t" >&2
    return 1
  fi
  local out
  if out="$(cd shell/src-tauri && cargo test --lib --quiet "$t" -- --exact 2>&1)" &&
    grep -q 'test result: ok\. 1 passed; 0 failed' <<<"$out"; then
    return 0
  fi
  printf 'make-the-answer-length-count northstar leg failed: %s\n%s\n' "$t" "$out" >&2
  return 1
}

py_test() {
  local t="$1" out
  if out="$(uv run pytest -q "tests/unit/test_sidecar.py::$t" 2>&1)" &&
    grep -qE '(^|[^0-9])1 passed([^0-9]|$)' <<<"$out"; then
    return 0
  fi
  printf 'make-the-answer-length-count northstar leg failed: %s\n%s\n' "$t" "$out" >&2
  return 1
}

ui_test() {
  local name="$1" out
  if out="$(cd shell/ui && pnpm exec playwright test tests/settings-controls.spec.ts -g "$name" 2>&1)" &&
    grep -qF '✓' <<<"$out" &&
    grep -qF "$name" <<<"$out" &&
    grep -qE '(^|[^0-9])1 passed([^0-9]|$)' <<<"$out"; then
    return 0
  fi
  printf 'make-the-answer-length-count northstar leg failed: playwright "%s"\n%s\n' "$name" "$out" >&2
  return 1
}

# 1. Settings keeps the two positions and resets an unknown one to short.
if rust_test settings::tests::settings_roundtrip_preserves_values &&
  rust_test settings::tests::normalize_resets_invalid_enums_and_keeps_valid; then
  n=$((n + 1))
else
  printf 'make-the-answer-length-count northstar leg failed: settings keep normal and reset unknown to short\n' >&2
fi

# 2. Every ask route carries the length through the one helper: the typed
#    session.ask, the shared voiced ask (voice button and push-to-talk), and a
#    stored value other than normal leaves as short.
if rust_test brain::tests::the_typed_session_ask_route_carries_the_saved_answer_length &&
  rust_test ask::tests::the_shared_voiced_ask_carries_the_saved_answer_length &&
  rust_test ask::tests::answer_length_rides_on_the_site_payload_without_touching_it &&
  rust_test ask::tests::answer_length_reads_an_unknown_stored_value_as_short &&
  grep -qF 'ask::voiced_ask(' shell/src-tauri/src/lib.rs &&
  grep -qF 'brain.send("session.ask", asked.params)' shell/src-tauri/src/lib.rs; then
  n=$((n + 1))
else
  printf 'make-the-answer-length-count northstar leg failed: all three ask routes carry the setting\n' >&2
fi

# 3. Moving the switch reaches the next ask with no relaunch.
if rust_test ask::tests::the_scope_is_read_at_ask_time; then
  n=$((n + 1))
else
  printf 'make-the-answer-length-count northstar leg failed: a moved switch reaches the next ask\n' >&2
fi

# 4. The brain asks normal for the reasons/steps in a short paragraph.
if py_test test_answer_length_normal_asks_for_a_paragraph; then
  n=$((n + 1))
else
  printf 'make-the-answer-length-count northstar leg failed: normal asks for a paragraph\n' >&2
fi

# 5. Short is the default and unknown falls back to it, and the prompt states
#    length exactly once with no fixed concise claim.
if py_test test_answer_length_short_is_the_default &&
  py_test test_answer_length_appears_exactly_once; then
  n=$((n + 1))
else
  printf 'make-the-answer-length-count northstar leg failed: short default and one length line\n' >&2
fi

# 6. Settings ships the wired Answer length control with its visual proof.
image="docs/evidence/2026-12-10/make-the-answer-length-count/ui-answer-length.png"
if ui_test "the saved Answer length control is drawn in Settings and persists through set_settings" &&
  test -s "$image" &&
  grep -qF "]($image)" docs/prd/make-the-answer-length-count.md; then
  n=$((n + 1))
else
  printf 'make-the-answer-length-count northstar leg failed: wired Answer length control and visual proof\n' >&2
fi

echo "$n"
test "$n" -eq 6
