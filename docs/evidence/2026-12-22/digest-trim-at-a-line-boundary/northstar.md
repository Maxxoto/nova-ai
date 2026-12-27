# Northstar — digest-trim-at-a-line-boundary

- **Requirement:** answered PR #212 review — the northstar command now counts the
  dropped-fact marker guarantee and the metric targets all four guarantees.
- **Metric:** Count of the feature's four prompt guarantees that hold: a capped digest ends
  on a whole fact line, dropped facts are named in a truncation marker that counts only
  facts, a fitting digest is returned byte-identical, and a digest whose only overflow is
  trailing blank lines carries no marker.
- **Target:** 4

## Command

Run from the repository root:

```bash
out=$(uv run pytest -q tests/unit/test_sidecar.py::test_digest_ends_at_a_line_boundary tests/unit/test_sidecar.py::test_digest_marks_what_it_dropped tests/unit/test_sidecar.py::test_digest_under_cap_unchanged tests/unit/test_sidecar.py::test_digest_marker_counts_only_dropped_facts --disable-warnings); st=$?; n=$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+'); n="${n:-0}"; echo "$n"; test "$st" -eq 0 && test "$n" -eq 4 && printf '%s\n' "$out" | grep -qE '^4 passed(, [0-9]+ warnings?)? in [0-9.]+s( \([0-9]+:[0-9]{2}:[0-9]{2}\))?$'
```

## Output

```text
4
```

Exit status `0`. The pytest summary line was:

```text
4 passed, 8 warnings in 0.25s
```

## Verdict

PASS — measured `4` against target `4` on 2026-12-22.

The feature's user-visible path is the prompt digest `_memory_digest` builds from
`memory.digest`. `memory.rs:refresh_digest` writes a real digest with `#`/`##` headings and
blank lines around `- ` fact lines, but `_trim_digest` counted every dropped line as a
"fact line". A capped digest therefore overstated what it dropped, and a digest whose only
overflow was trailing blank lines emitted a truncation marker naming dropped facts when none
were dropped (e.g. `fact(1599 chars) + "\n\n"` reported `1 more fact line(s)`).

Fixed test-first:

- `tests/unit/test_sidecar.py::test_digest_marker_counts_only_dropped_facts` failed before
  the change with `[digest truncated: 1 more fact line(s) did not fit]` on the all-facts-fit
  fixture, and pins the real-digest case (blank lines and `## procedural` heading in the
  dropped tail must count as 2 facts, not 6). Scenario 3 now also pins the case where the
  cap lands on a blank separator while a later fact drops, so the kept block cannot end on
  that blank line before the marker.
- `src/app/interfaces/sidecar/server.py`: `_trim_digest` now counts only non-blank,
  non-heading lines as dropped facts, never emits a marker when zero facts were dropped, and
  strips trailing blank lines before appending the marker. `_is_digest_fact`'s docstring now
  states that any non-blank, non-heading line counts as a fact; `dropped_from` is
  initialised to the past-the-end sentinel `len(lines)`, so a single over-cap line stays
  whole with no marker and scenario 4 pins that.

The repository gate on the same tree:

```text
GATE: PASS
```
