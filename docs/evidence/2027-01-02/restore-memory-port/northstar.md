# Northstar — restore-memory-port

- **Requirement:** measure job — the northstar was due a measurement (3 days since 2026-12-30).
- **Metric:** Count of the feature's thirteen pinned guarantees that hold: five memory-port and thread-clearing checks (port resolves, adapter imports, cleared thread reads back empty, other threads stay intact, clearing twice succeeds) and eight long-term-memory checks (unknown user returns `None`, stored memories return trimmed, five empty-result cases return `None`, and structured search results are preserved)
- **Target:** 13

## Command

Run from the repository root:

```bash
bash scripts/northstar/restore-memory-port.sh
```

## Output

Re-ran the command above on this branch on 2027-01-02:

```text
13
```

Exit status `0`.

## Audit

The feature is a harness surface (`MemoryPort` and `InMemoryMemoryAdapter`) with no UI
controls to audit. Re-read `src/app/adapters/memory/in_memory_adapter.py` and
`src/app/domain/ports/memory_port.py`: the port declares the four methods the adapter
fills, `clear_conversation_memory` deletes the thread checkpoint state and then verifies
the read-back, and the long-term read treats the four empty JSON shapes (null, `[]`,
`{}`, and blank) as no memories, returns stored memories trimmed, and preserves
structured list/object results as JSON.

The audit found one dead path: `store_long_term_memory(user_id, content, metadata=...)`
accepted the documented `metadata` argument, ignored it, and still returned `True`.
A test-first fix (`test_store_long_term_memory_persists_metadata`) failed with the
metadata missing from the stored item and passes now; when metadata is provided the
adapter writes it to the user's `("memories", user_id)` namespace alongside the content,
so the stored item and the read-back both carry it.

## Verdict

PASS — measured `13` against target `13` on 2027-01-02.
