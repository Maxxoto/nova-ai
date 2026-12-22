#!/usr/bin/env bash
# Northstar for transcribe-my-language (docs/prd/transcribe-my-language.md).
#
# Prints one number on stdout: how many of the feature's six language
# guarantees hold. Exits 0 only at the target (6). Diagnostics stay on stderr.
set -uo pipefail

root="$(git rev-parse --show-toplevel)" || {
  echo 0
  exit 1
}
cd "$root" || {
  echo 0
  exit 1
}

list="$(cd shell/src-tauri && cargo test --lib -- --list 2>&1)"
listed=$?
if [ "$listed" -ne 0 ]; then
  printf 'transcribe-my-language northstar: cargo test --list failed (exit %s), so no rust leg ran\n%s\n' \
    "$listed" "$list" >&2
  echo 0
  exit 1
fi

n=0

rust_test() {
  local t="$1"
  if ! printf '%s\n' "$list" | grep -qx "$t: test"; then
    printf 'transcribe-my-language northstar leg failed: %s is not in the test list\n' "$t" >&2
    return 1
  fi
  local out
  if out="$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>&1)" &&
    printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then
    return 0
  fi
  printf 'transcribe-my-language northstar leg failed: %s\n%s\n' "$t" "$out" >&2
  return 1
}

for t in \
  models::tests::the_model_row_reports_its_languages \
  settings::tests::stt_language_round_trips_and_rejects_unknown \
  voice::tests::parakeet_refuses_a_language_it_cannot_serve \
  voice::tests::the_setting_reaches_the_whisper_params; do
  if rust_test "$t"; then n=$((n + 1)); fi
done

if out="$(uv run pytest -q tests/unit/test_meeting_note.py::test_the_note_records_its_language --disable-warnings 2>&1)" &&
  printf '%s\n' "$out" | grep -q '^1 passed'; then
  n=$((n + 1))
else
  printf 'transcribe-my-language northstar leg failed: tests/unit/test_meeting_note.py::test_the_note_records_its_language\n%s\n' "$out" >&2
fi

# The newest capture, not a pinned old date, so a visible change to the row
# recaptures its evidence and this leg follows it instead of certifying a stale
# image (review, PR #231 finding 2).
image="$(find docs/evidence -path '*/transcribe-my-language/ui-language-row.png' \
  -type f -size +0c 2>/dev/null | sort | tail -n 1)"
if [ -n "$image" ] && test -s "$image"; then
  n=$((n + 1))
else
  printf 'transcribe-my-language northstar leg failed: no non-empty docs/evidence/*/transcribe-my-language/ui-language-row.png\n' >&2
fi

echo "$n"
test "$n" -eq 6
