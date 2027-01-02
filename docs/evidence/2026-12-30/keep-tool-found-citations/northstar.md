# Northstar — keep-tool-found-citations

- **Requirement:** measure job — the northstar was due a measurement (8 days since 2026-12-22).
- **Metric:** Count of the feature's three end-to-end citation guarantees that hold: a tool-found citation survives, the streamed answer equals the final answer, and an invented citation is removed
- **Target:** 3

## Command

Run from the repository root:

```bash
if out=$(uv run pytest -q tests/unit/test_sidecar.py::test_tool_found_citation_survives tests/unit/test_sidecar.py::test_stream_matches_answer tests/unit/test_sidecar.py::test_invented_citation_is_stripped --disable-warnings); then rc=0; else rc=$?; fi; n=$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+' | head -1 || true); n="${n:-0}"; echo "$n"; test "$rc" -eq 0 && test "$n" -eq 3
```

## Output

Re-run on 2026-12-30:

```text
3
```

Raw pytest output:

```text
...                                                                      [100%]
3 passed in 1.95s
```

Exit status `0`.

## Audit and improvement

The feature's user-visible path is the answer stream and the final answer. While
auditing the citation guard at target, a gap was found: `_record_tool_result`
collected capture ids only from `capture_lookup`, so a capture id the model was
shown by `timeline_query` was still deleted as fabricated.

Fixed test-first in `src/app/interfaces/sidecar/server.py` (`_CAPTURE_ID_TOOLS`
now covers `capture_lookup` and `timeline_query`) and pinned by
`tests/unit/test_sidecar.py::test_timeline_found_citation_survives`, which failed
before the change with:

```text
E           AssertionError: the id timeline_query returned must survive
E           assert '[cap_TL1]' in 'You captured Finder at 14:02.'
FAILED tests/unit/test_sidecar.py::test_timeline_found_citation_survives - As...
```

and passes after:

```text
.                                                                        [100%]
1 passed in 0.62s
```

## Repository gate

Run after the change:

```text
175 passed, 10 warnings in 39.24s
ALL CHECKS PASSED
rust: 461 passed
GATE: PASS
```

## Verdict

PASS — measured `3` against target `3` on 2026-12-30.
