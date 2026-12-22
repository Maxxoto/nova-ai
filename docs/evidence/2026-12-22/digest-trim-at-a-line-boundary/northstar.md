# Northstar — digest-trim-at-a-line-boundary

- **Requirement:** measure job — the northstar was last measured on 2026-12-19, older than
  the 3-day refresh window.
- **Metric:** Count of the feature's three prompt guarantees that hold: a capped digest ends
  on a whole fact line, dropped facts are named in a truncation marker, and a fitting digest
  is returned byte-identical.
- **Target:** 3

## Command

Run from the repository root:

```bash
out=$(uv run pytest -q tests/unit/test_sidecar.py::test_digest_ends_at_a_line_boundary tests/unit/test_sidecar.py::test_digest_marks_what_it_dropped tests/unit/test_sidecar.py::test_digest_under_cap_unchanged --disable-warnings); st=$?; n=$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+'); n="${n:-0}"; echo "$n"; test "$st" -eq 0 && test "$n" -eq 3 && printf '%s\n' "$out" | grep -qE '^3 passed(, [0-9]+ warnings?)? in [0-9.]+s( \([0-9]+:[0-9]{2}:[0-9]{2}\))?$'
```

## Output

```text
3
```

Exit status `0`. The pytest summary line was:

```text
3 passed, 8 warnings in 0.22s
```

## Verdict

PASS — measured `3` against target `3` on 2026-12-22.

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
  dropped tail must count as 2 facts, not 6).
- `src/app/interfaces/sidecar/server.py`: `_trim_digest` now counts only non-blank,
  non-heading lines as dropped facts, never emits a marker when zero facts were dropped, and
  strips trailing blank lines before appending the marker.

Red before the fix:

```text
FAILED tests/unit/test_sidecar.py::test_digest_marker_counts_only_dropped_facts
E       AssertionError: no fact was dropped, so no truncation marker may claim one:
        '...\n\n\n[digest truncated: 1 more fact line(s) did not fit]'
```

Green after the fix (the three northstar tests plus the new one):

```text
....                                                                     [100%]
4 passed, 8 warnings in 0.20s
```

A real-shaped digest generated in the `memory.rs` format (with `## semantic` / `## procedural`
sections and trailing blank lines) now reports `13 more fact line(s)` instead of counting the
section heading and blank lines as facts (`18` before).

The repository gate on the same tree:

```text
GATE: PASS
```
