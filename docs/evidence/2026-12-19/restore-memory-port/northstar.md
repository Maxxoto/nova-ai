# Northstar — restore-memory-port

- **Requirement:** measure job — the northstar was due a measurement (4 days since 2026-12-15).
- **Metric:** Count of the feature's five guarantees that hold: the port resolves from the domain ports package, the adapter imports, a cleared thread reads back empty, other threads stay intact, and clearing twice succeeds
- **Target:** 5

## Command

Run from the repository root:

```bash
out=$(uv run pytest -q tests/unit/test_memory_port.py::test_port_resolves_from_domain_ports tests/unit/test_memory_adapter.py::test_adapter_module_imports tests/unit/test_memory_adapter.py::test_clear_conversation_memory_clears_thread tests/unit/test_memory_adapter.py::test_clear_conversation_memory_isolates_other_threads tests/unit/test_memory_adapter.py::test_clear_conversation_memory_is_idempotent --disable-warnings); rc=$?; n=$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+'); n="${n:-0}"; echo "$n"; test "$rc" -eq 0 && test "$n" -eq 5
```

## Output

```text
5
```

Exit status `0`.

## Verdict

PASS — measured `5` against target `5` on 2026-12-19.

The feature is a harness surface with no UI controls or user-visible dead paths; all five
guarantees hold and no new gap was found to fix in this run.

The repository gate on the same tree:

```text
126 passed, 10 warnings in 24.37s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 346 passed
GATE: PASS
```
