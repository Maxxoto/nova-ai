# Northstar — digest-trim-at-a-line-boundary

- **Requirement:** measure job — the northstar was last measured on 2026-12-15, older than
  the 3-day refresh window.
- **Metric:** Count of the feature's three prompt guarantees that hold: a capped digest ends
  on a whole fact line, dropped facts are named in a truncation marker, and a fitting digest
  is returned byte-identical.
- **Target:** 3

## Command

Run from the repository root:

```bash
out=$(uv run pytest -q tests/unit/test_sidecar.py::test_digest_ends_at_a_line_boundary tests/unit/test_sidecar.py::test_digest_marks_what_it_dropped tests/unit/test_sidecar.py::test_digest_under_cap_unchanged --disable-warnings); st=$?; n=$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+'); n="${n:-0}"; echo "$n"; test "$st" -eq 0 && test "$n" -eq 3 && printf '%s\n' "$out" | grep -qE '^3 passed(, [0-9]+ warnings?)? in [0-9.]+s$'
```

## Output

```text
3
```

Exit status `0`.

## Verdict

PASS — measured `3` against target `3` on 2026-12-19.

The three tests named by the metric all pass; the command was re-run as written on 2026-12-19:

```text
...                                                                      [100%]
3 passed, 8 warnings in 0.34s
```

(`--disable-warnings` still prints the warning count on this pytest; the command's
anchored summary check greps the whole output and rejects `skipped`, `deselected`,
`failed` and `error`.)

The feature's user-visible path is the sidecar prompt digest; a read of `_trim_digest` and
`_memory_digest` found no dead control or friction to fix. The repository gate on the same
tree:

```text
GATE: PASS
```
