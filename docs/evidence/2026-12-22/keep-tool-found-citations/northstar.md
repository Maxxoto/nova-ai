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

## Review fix (PR #210)

The review asked that stripping a marker not rewrite the rest of the answer, and that
the cleanup also handle a closing bracket and a line-start marker. Fixed test-first:
`test_invented_citation_removal_preserves_unrelated_text` failed before the change
(code indentation, hard break and double spaces were rewritten; `(ATP )` and a leading
space remained) and passes after, and `test_stream_matches_answer` now also asserts the
streamed delta never carries the dropped marker.

## Repository gate

Run after the review fix:

```text
128 passed, 10 warnings in 27.89s
ALL CHECKS PASSED
rust: 346 passed
GATE: PASS
```

## Second review fix (PR #210)

The review asked that a marker alone on its line leave no whitespace-only line
behind and that an indented line-start marker be pinned. Fixed test-first: the
fixture now includes `"    [mem_FAKE] indented"` (indentation preserved) and
`"    [mem_FAKE]"` (cleaned to an empty line) in
`test_invented_citation_removal_preserves_unrelated_text`. It failed before the
change with a trailing `"    "` line and passes after.

Repository gate re-run on 2026-12-23:

```text
128 passed, 10 warnings in 24.61s
ALL CHECKS PASSED
rust: 346 passed
GATE: PASS
```

## Re-measure after the review fixes

Re-ran the northstar command on 2026-12-23 at head `99bdbd21`:

```text
...                                                                      [100%]
3 passed in 2.09s
```

## Verdict

PASS — measured `3` against target `3` on 2026-12-23.
