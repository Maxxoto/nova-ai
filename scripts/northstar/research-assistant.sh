#!/usr/bin/env bash
# Northstar for research-assistant (docs/prd/research-assistant.md).
#
# Prints one number on stdout: how many of the feature's eight guarantees hold.
# Exits 0 only when the count equals the target (8). A failed leg is named on
# stderr so a red metric can be diagnosed.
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
  printf 'research-assistant northstar: cargo test --list failed, so none of the rust legs ran\n' >&2

rust_leg() {
  local ok=1
  for t in "$@"; do
    if printf '%s\n' "$list" | grep -qx "$t: test" &&
      out="$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null)" &&
      printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then
      continue
    fi
    printf 'research-assistant northstar leg failed: %s\n' "$t" >&2
    ok=0
  done
  [ "$ok" -eq 1 ] && n=$((n + 1))
}

rust_leg \
  search::tests::search_key_round_trips_through_the_keychain \
  search::tests::saving_or_clearing_a_search_key_recycles_the_brain
rust_leg supervisor::tests::research_steps_reach_the_panel_and_abort_keeps_findings

leg() {
  local want="$1"
  shift
  if out="$(uv run pytest -q "$@" --disable-warnings 2>/dev/null)" &&
    printf '%s\n' "$out" | grep -q "^${want} passed"; then
    n=$((n + 1))
  else
    printf 'research-assistant northstar leg failed: %s\n' "$*" >&2
  fi
}

leg 1 tests/unit/test_research.py::test_research_budget_is_separate_from_the_ask_budget
leg 1 tests/unit/test_research.py::test_plans_sub_questions_before_searching
leg 2 tests/unit/test_research.py::test_fetch_refuses_non_http_and_private_hosts \
  tests/unit/test_research.py::test_fetch_caps_the_bytes_it_reads_per_source
leg 2 tests/unit/test_research.py::test_every_finding_cites_a_fetched_url \
  tests/unit/test_research.py::test_a_brief_with_nothing_sourced_says_so
leg 3 tests/unit/test_research.py::test_brief_is_saved_with_its_sources \
  tests/unit/test_research.py::test_brief_is_saved_without_a_vault \
  tests/unit/test_research.py::test_a_finished_job_files_its_brief_through_the_sidecar

image="docs/evidence/2026-12-10/research-assistant/ui-research-brief.png"
if [ -s "$image" ] && grep -qF "]($image)" docs/prd/research-assistant.md; then
  n=$((n + 1))
else
  printf 'research-assistant northstar leg failed: PRD does not carry %s\n' "$image" >&2
fi

echo "$n"
test "$n" -eq 8
