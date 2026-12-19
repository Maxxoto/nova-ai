# Northstar — keep-tool-found-citations

- **Requirement:** measure job — the northstar was due a measurement (4 days since 2026-12-15).
- **Metric:** Count of the feature's three end-to-end citation guarantees that hold: a tool-found citation survives, the streamed answer equals the final answer, and an invented citation is removed
- **Target:** 3

## Command

Run from the repository root:

```bash
if out=$(uv run pytest -q tests/unit/test_sidecar.py::test_tool_found_citation_survives tests/unit/test_sidecar.py::test_stream_matches_answer tests/unit/test_sidecar.py::test_invented_citation_is_stripped --disable-warnings); then rc=0; else rc=$?; fi; n=$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+' | head -1 || true); n="${n:-0}"; echo "$n"; test "$rc" -eq 0 && test "$n" -eq 3
```

## Output

Re-run on 2026-12-19 with the updated command on this tree:

```text
3
```

Raw pytest summary: `3 passed in 2.18s`. Exit status `0`.

## Verdict

PASS — measured `3` against target `3` on 2026-12-19.

The three end-to-end citation guarantees hold on this tree. The citation guard has no
Settings control of its own; the user-visible path is the answer stream and the final
answer, which match, and an invented citation is still removed.

The repository gate on the same tree:

```text
126 passed, 10 warnings in 24.77s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 346 passed
GATE: PASS
```
