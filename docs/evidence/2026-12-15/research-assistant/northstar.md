# Northstar — research-assistant

- **Requirement:** northstar job — the built feature had no complete `## Northstar` metric.
- **Metric:** Count of the feature's eight shipped guarantees that hold: the search key
  round-trips through its own Keychain entry and reaches the sidecar as BRAVE_API_KEY, a
  research job reports its own 12-step budget while an ask keeps 3, the plan is written
  before the first search and answers the sub-questions in order, the fetcher refuses
  non-http(s) and private hosts and caps bytes per source, every surviving finding cites a
  fetched URL and an unsourced brief says so, the panel shows each step and Esc keeps the
  findings, a finished brief lands in memory with its sources and in the vault without
  overwriting a note, and the PRD carries the running-job and finished-brief image.
- **Target:** 8

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'research-assistant northstar: cargo test --list failed, so none of the rust legs ran\n' >&2; for t in search::tests::search_key_round_trips_through_the_keychain supervisor::tests::research_steps_reach_the_panel_and_abort_keeps_findings; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'research-assistant northstar leg failed: %s\n' "$t" >&2; fi; done; leg() { local want="$1"; shift; if out=$(uv run pytest -q "$@" --disable-warnings 2>/dev/null) && printf '%s\n' "$out" | grep -q "^${want} passed"; then n=$((n+1)); else printf 'research-assistant northstar leg failed: %s\n' "$*" >&2; fi; }; leg 1 tests/unit/test_research.py::test_research_budget_is_separate_from_the_ask_budget; leg 1 tests/unit/test_research.py::test_plans_sub_questions_before_searching; leg 2 tests/unit/test_research.py::test_fetch_refuses_non_http_and_private_hosts tests/unit/test_research.py::test_fetch_caps_the_bytes_it_reads_per_source; leg 2 tests/unit/test_research.py::test_every_finding_cites_a_fetched_url tests/unit/test_research.py::test_a_brief_with_nothing_sourced_says_so; leg 3 tests/unit/test_research.py::test_brief_is_saved_with_its_sources tests/unit/test_research.py::test_brief_is_saved_without_a_vault tests/unit/test_research.py::test_a_finished_job_files_its_brief_through_the_sidecar; if [ -s docs/evidence/2026-12-10/research-assistant/ui-research-brief.png ]; then n=$((n+1)); else printf 'research-assistant northstar leg failed: docs/evidence/2026-12-10/research-assistant/ui-research-brief.png\n' >&2; fi; echo "$n"; test "$n" -eq 8
```

## Output

```text
8
```

Exit status `0`.

## Verdict

PASS — measured `8` against target `8` on 2026-12-15.

The repository gate on the same tree:

```text
126 passed, 10 warnings in 25.70s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 346 passed
GATE: PASS
```
