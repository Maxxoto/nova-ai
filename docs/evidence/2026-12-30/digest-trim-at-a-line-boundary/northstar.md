# Northstar — digest-trim-at-a-line-boundary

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

PASS — measured `4` against target `4` on 2026-12-30.

The audited user-visible path is the prompt digest `_memory_digest` builds from
`memory.digest`. The four guarantees remain pinned by their tests; no dead control or
friction was found in this sidecar-only path, so no behavioural change was made in this
measurement run.

The repository gate on the same tree:

```text
GATE: PASS
```
