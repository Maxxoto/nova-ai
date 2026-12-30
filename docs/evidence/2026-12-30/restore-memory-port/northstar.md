# Northstar — restore-memory-port

- **Requirement:** measure job — the northstar was due a measurement (3 days since 2026-12-27).
- **Metric:** Count of the feature's twelve pinned guarantees that hold: five memory-port and thread-clearing checks (port resolves, adapter imports, cleared thread reads back empty, other threads stay intact, clearing twice succeeds) and seven long-term-memory checks (unknown user returns `None`, stored memories return trimmed, and five empty search shapes return `None`)
- **Target:** 12

## Command

Run from the repository root:

```bash
bash scripts/northstar/restore-memory-port.sh
```

## Output

Re-ran the command above on this branch on 2026-12-30:

```text
12
```

Exit status `0`.

## Audit

The feature is a harness surface (`MemoryPort` and `InMemoryMemoryAdapter`) with no UI
controls to audit. Re-read `src/app/adapters/memory/in_memory_adapter.py` and
`src/app/domain/ports/memory_port.py`: the port declares the four methods the adapter
fills, `clear_conversation_memory` deletes the thread checkpoint state and then verifies
the read-back, and the long-term read treats every empty search shape as no memories
while returning stored memories trimmed. The northstar pins all twelve relevant unit
tests so a regression in the long-term read lowers the number. No dead path or friction
was found.

## Verdict

PASS — measured `12` against target `12` on 2026-12-30.
