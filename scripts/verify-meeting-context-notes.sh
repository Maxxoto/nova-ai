#!/usr/bin/env bash
# Northstar for contextual-meeting-notes
# (docs/prd/contextual-meeting-notes.md).
#
# Prints one number on stdout: how many of the six guarantees hold on the
# 60 s Project Atlas meeting fixture — overlap duplicates removed with citations
# kept, source/speaker labels on transcript lines, Summary/Decisions/Action
# items populated with owners/deadlines, every claim cites a real chunk, the
# live stop writes the structured note into the vault, and offline mode
# produces a structured note with no model call. Exits 0 only at the target (6);
# diagnostics stay on stderr.
set -uo pipefail

# shellcheck source=scripts/northstar/lib.sh
. "$(dirname "${BASH_SOURCE[0]}")/northstar/lib.sh"

northstar_slug="contextual-meeting-notes"

root="$(git rev-parse --show-toplevel)" || {
  echo 0
  exit 1
}
cd "$root" || {
  echo 0
  exit 1
}

n=0

# Python legs run against the committed fixture's gates. A gate passes only when
# pytest exits 0 and reports exactly one passed test.
northstar_py_leg() {
  local t="$1" what="${2:-}"
  local out
  if out="$(uv run pytest -q "$t" 2>&1)" &&
    grep -qE '(^|[^0-9])1 passed([^0-9]|$)' <<<"$out"; then
    n=$((n + 1))
  else
    printf '%s northstar leg failed: %s\n%s\n' "$northstar_slug" "${what:-$t}" "$out" >&2
  fi
}

# 1. R1: overlap duplicates collapse while every sentence keeps its chunk citation.
northstar_py_leg \
  "tests/unit/test_meeting_preprocess.py::test_overlap_dedupe_keeps_citations" \
  "overlap dedupe keeps citations"

# Rust legs need the full test list first so a missing test lowers the metric.
list="$(cd shell/src-tauri && cargo test --lib -- --list 2>&1)" || {
  printf '%s northstar: cargo test --list failed, so none of the rust legs ran\n' "$northstar_slug" >&2
  printf '%s\n' "$list" >&2
  list=""
}

# 2. R2: transcript lines carry the microphone/call source label.
northstar_rust_leg meeting_recorder::tests::meeting_transcript_lines_carry_source_label \
  "transcript lines carry the source label"

# 3. R3: the summary uses meeting context and populates each section with owners/deadlines.
northstar_py_leg \
  "tests/unit/test_meeting_context_summary.py::test_summarizes_decisions_actions_with_context" \
  "summary sections carry owners and deadlines"

# 4. R4: every claim cites a real chunk; invented citations are rejected.
northstar_py_leg \
  "tests/unit/test_meeting_context_summary.py::test_rejects_unknown_citations" \
  "every claim cites a real chunk"

# 5. R5: the live stop path writes the structured note into the daily vault note.
northstar_rust_leg meeting_capture::tests::meeting_stop_writes_structured_note \
  "live stop writes the structured note"

# 6. R6: offline mode produces a structured note with no model call.
northstar_py_leg \
  "tests/unit/test_meeting_context_summary.py::test_offline_fallback_needs_no_model_call" \
  "offline mode creates a structured note without a model call"

echo "$n"
test "$n" -eq 6
