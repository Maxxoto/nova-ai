# Northstar — restore-memory-port

- **Requirement:** measure job — the northstar was due a measurement (3 days since 2026-12-19).
- **Metric:** Count of the feature's five guarantees that hold: the port resolves from the domain ports package, the adapter imports, a cleared thread reads back empty, other threads stay intact, and clearing twice succeeds
- **Target:** 5

## Command

Run from the repository root:

```bash
bash scripts/northstar/restore-memory-port.sh
```

## Output

Re-ran the command above on this branch on 2026-12-22:

```text
5
```

Exit status `0`. The underlying pytest summary:

```text
.....                                                                    [100%]
5 passed, 1 warning in 0.20s
```

## Audit

The feature is a harness surface (`MemoryPort` and `InMemoryMemoryAdapter`) with no UI
controls to audit. Re-read `src/app/adapters/memory/in_memory_adapter.py` and
`src/app/domain/ports/memory_port.py`: the port declares the four methods the adapter
fills, `clear_conversation_memory` deletes the thread checkpoint state and then verifies
the read-back, and no dead path or friction was found.

## Verdict

PASS — measured `5` against target `5` on 2026-12-22.
