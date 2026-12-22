# Northstar — keep-tool-found-citations

- **Requirement:** measure job — the northstar was due a measurement (3 days since 2026-12-19).
- **Metric:** Count of the feature's three end-to-end citation guarantees that hold: a tool-found citation survives, the streamed answer equals the final answer, and an invented citation is removed
- **Target:** 3

## Command

Run from the repository root:

```bash
if out=$(uv run pytest -q tests/unit/test_sidecar.py::test_tool_found_citation_survives tests/unit/test_sidecar.py::test_stream_matches_answer tests/unit/test_sidecar.py::test_invented_citation_is_stripped --disable-warnings); then rc=0; else rc=$?; fi; n=$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+' | head -1 || true); n="${n:-0}"; echo "$n"; test "$rc" -eq 0 && test "$n" -eq 3
```

## Output

Re-run on 2026-12-22 after the citation-prose cleanup:

```text
3
```

Raw pytest output:

```text
...                                                                      [100%]
3 passed in 1.84s
```

Exit status `0`.

## Audit and improvement

The user-visible path is the answer stream and the final answer. While auditing the
citation guard at target, a spacing defect was found: stripping a fabricated citation
left a stray space before punctuation (`"Krebs makes ATP ."`). Fixed test-first in
`src/app/interfaces/sidecar/server.py`:

```text
$ uv run pytest -q tests/unit/test_sidecar.py::test_invented_citation_removal_leaves_clean_prose --disable-warnings
.                                                                        [100%]
1 passed in 0.76s
```

The new assertion failed before the change with:

```text
AssertionError: assert 'Krebs makes ATP .' == 'Krebs makes ATP.'
```

## Verdict

PASS — measured `3` against target `3` on 2026-12-22.
