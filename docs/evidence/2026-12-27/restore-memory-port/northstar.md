# Northstar — restore-memory-port

- **Requirement:** measure job — the northstar was due a measurement (5 days since 2026-12-22).
- **Metric:** Count of the feature's five guarantees that hold: the port resolves from the domain ports package, the adapter imports, a cleared thread reads back empty, other threads stay intact, and clearing twice succeeds
- **Target:** 5

## Command

Run from the repository root:

```bash
bash scripts/northstar/restore-memory-port.sh
```

## Output

Re-ran the command above on this branch on 2026-12-27:

```text
5
```

Exit status `0`.

## Audit

The feature is a harness surface (`MemoryPort` and `InMemoryMemoryAdapter`) with no UI
controls to audit. The thread-clearing path still reads a cleared thread back as `None`,
leaves other threads intact and clears twice as `True`.

The audit found one contract bug in the adapter's other half: `get_longterm_memory`
returned LangMem's JSON string `[]` for a user with no stored memories, while
`MemoryPort.get_longterm_memory` promises `None` when none exist. A test written first
(`tests/unit/test_memory_adapter.py::test_longterm_memory_absent_for_unknown_user_is_none`)
failed on the old tree:

```text
> assert await adapter.get_longterm_memory("user-with-no-memories") is None
E AssertionError: assert '[]' is None
1 failed, 5 deselected
```

The adapter now treats an empty search result as no memories and returns `None`; the test
passes and the northstar command still prints `5`.

## Verdict

PASS — measured `5` against target `5` on 2026-12-27.
