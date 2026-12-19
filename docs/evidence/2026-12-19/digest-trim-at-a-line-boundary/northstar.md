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
out=$(uv run pytest -q tests/unit/test_sidecar.py::test_digest_ends_at_a_line_boundary tests/unit/test_sidecar.py::test_digest_marks_what_it_dropped tests/unit/test_sidecar.py::test_digest_under_cap_unchanged --disable-warnings); st=$?; n=$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+'); n="${n:-0}"; echo "$n"; test "$st" -eq 0 && test "$n" -eq 3 && printf '%s\n' "$out" | grep -qE '^3 passed(, [0-9]+ warnings?)? in [0-9.]+s( \([0-9]+:[0-9]{2}:[0-9]{2}\))?$'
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
3 passed, 8 warnings in 0.36s
```

(`--disable-warnings` still prints the warning count on this pytest; the command's
anchored summary check greps the whole output and rejects `skipped`, `deselected`,
`failed` and `error`. Pytest's `format_session_duration` prints bare seconds below 60s
and appends ` (H:MM:SS)` from 60s on, which the optional suffix in the pattern accepts.)

Verified on 2026-12-19 against the pytest `uv run` resolves here:

```text
$ uv run python -c 'import pytest; from _pytest.terminal import format_session_duration; print("pytest", pytest.__version__); [print(s, "->", format_session_duration(s)) for s in (0.36, 65.2, 3665.0)]'
pytest 8.4.2
0.36 -> 0.36s
65.2 -> 65.20s (0:01:05)
3665.0 -> 3665.00s (1:01:05)
```

And the anchored pattern accepts both duration forms while rejecting skipped/failed runs:

```text
$ for line in "3 passed, 8 warnings in 0.36s" "3 passed, 8 warnings in 65.20s (0:01:05)" "3 passed, 8 warnings in 3665.00s (1:01:05)" "3 passed, 1 skipped in 0.36s" "3 passed, 1 failed in 0.36s"; do
    if printf '%s\n' "$line" | grep -qE '^3 passed(, [0-9]+ warnings?)? in [0-9.]+s( \([0-9]+:[0-9]{2}:[0-9]{2}\))?$'; then r=accept; else r=reject; fi
    printf '%-45s %s\n' "$line" "$r"
  done
3 passed, 8 warnings in 0.36s                 accept
3 passed, 8 warnings in 65.20s (0:01:05)      accept
3 passed, 8 warnings in 3665.00s (1:01:05)    accept
3 passed, 1 skipped in 0.36s                  reject
3 passed, 1 failed in 0.36s                   reject
```

The feature's user-visible path is the sidecar prompt digest; a read of `_trim_digest` and
`_memory_digest` found no dead control or friction to fix. The repository gate on the same
tree:

```text
GATE: PASS
```
