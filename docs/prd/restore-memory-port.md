---
feature: restore-memory-port
branch: feat/restore-memory-port
base: stage
rfc: docs/rfc/RFC-0006-memory-system.md
surface: harness
order: 10
depends: []
---

# Restore the memory port and finish thread clearing

- **Owner:** Maxxoto
- **Status:** Implemented (2026-12-08) — 5/5 requirements ticked, merged in [#9](https://github.com/Maxxoto/nova-ai/pull/9); evidence in [`docs/evidence/2026-12-08/restore-memory-port/`](../evidence/2026-12-08/restore-memory-port/)
- **Refs:** `src/app/adapters/memory/in_memory_adapter.py:10`, `:53-58` ·
  `legacy/archive/src/app/domain/ports/memory_port.py`

## 1. Problem

The memory adapter cannot be imported. It asks for a port that only exists in the archive:

```
$ uv run python -c "import app.adapters.memory.in_memory_adapter"
ModuleNotFoundError: No module named 'app.domain.ports.memory_port'
```

`legacy/archive/src/app/domain/ports/memory_port.py` holds the contract, but
`src/app/domain/ports/` holds only `llm_client_port.py`, so every `src/` caller of the
adapter is dead on arrival.

The adapter also carries the author's own placeholder at line 55:

```python
async def clear_conversation_memory(self, thread_id: str) -> bool:
    # TODO: IMPLEMENT LATER
    ...
    return True
```

It answers `True` without clearing anything, so `get_conversation_history(thread_id)`
keeps returning the messages the caller asked to forget.

**Cost:** a user who clears a conversation is told it worked and then keeps sending that
conversation's private history to the model. On a local-first product, "cleared" that is
not cleared is the worst possible answer.

## 2. Solution

Restore `MemoryPort` under `src/app/domain/ports/memory_port.py` as the abstract contract
the adapter already implements, and make `clear_conversation_memory` delete that thread's
checkpoint state from the `InMemorySaver`, so the thread reads back empty, other threads
are untouched, and a second clear still reports success.

| Rejected | Reason |
| --- | --- |
| Delete the adapter and the port | `src/app/domain/ports/` is the hexagonal convention this repo follows; removing its only memory adapter deletes the shape a storage-backed adapter must copy |
| Import the port from `legacy/archive/src` | `legacy/` is archive, not a package the app ships; importing across it would make the archive load-bearing |
| Clear by starting a "new conversation" id | Moves the leak instead of removing it: the old thread stays readable and the caller's id no longer resolves |

## Northstar

- **Metric:** Count of the feature's thirteen pinned guarantees that hold: five memory-port and thread-clearing checks (port resolves, adapter imports, cleared thread reads back empty, other threads stay intact, clearing twice succeeds) and eight long-term-memory checks (unknown user returns `None`, stored memories return trimmed, five empty-result cases return `None`, and structured search results are preserved)
- **Command:** `bash scripts/northstar/restore-memory-port.sh` → one number on stdout, exit 0 only at the target with pytest passing (the script selects the thirteen tests by node id, with one selector covering the five parametrised empty-result cases, and fails closed on a red pytest or missing summary, so the PRD and dated evidence name the same script)
- **Target:** 13
- **Last measured:** 13 — 2027-01-02

## 3. Requirements

- [x] R1 — When the application imports the memory port, the module shall resolve from
  `src/app/domain/ports/memory_port.py` with the abstract methods the adapter implements.
  - Serves: the import failure above.
  - Gate: `uv run python -c "from app.domain.ports.memory_port import MemoryPort"` → exit 0
  · evidence: docs/evidence/2026-12-08/restore-memory-port/R1.md
- [x] R2 — When the application imports the adapter, the import shall succeed.
  - Serves: the import failure above.
  - Gate: `uv run python -c "from app.adapters.memory.in_memory_adapter import InMemoryMemoryAdapter"` → exit 0
  · evidence: docs/evidence/2026-12-08/restore-memory-port/R2.md
- [x] R3 — When `clear_conversation_memory(thread_id)` returns, `get_conversation_history(thread_id)`
  shall return `None`.
  - Serves: "cleared" must mean cleared.
  - Gate: `uv run pytest tests/unit/test_memory_adapter.py -q -k clears_thread` → `1 passed`
  · evidence: docs/evidence/2026-12-08/restore-memory-port/R3.md
- [x] R4 — When one thread is cleared, the adapter shall not change any other thread's
  history.
  - Serves: clearing must not destroy unrelated context.
  - Gate: `uv run pytest tests/unit/test_memory_adapter.py -q -k isolates_other_threads` → `1 passed`
  · evidence: docs/evidence/2026-12-08/restore-memory-port/R4.md
- [x] R5 — When a thread is cleared twice, the adapter shall return `True` both times.
  - Serves: idempotence, so a retry after a crash cannot fail the caller.
  - Gate: `uv run pytest tests/unit/test_memory_adapter.py -q -k is_idempotent` → `1 passed`
  · evidence: docs/evidence/2026-12-08/restore-memory-port/R5.md

### Baseline gate

`bash ~/.orca/automations/nova-ai-loop/gate.sh` must print `GATE: PASS` before any box above is ticked.

## 4. Out of scope

- No persistent storage adapter; this is the in-memory one.
- No change to `MemoryPort`'s method set beyond what the adapter already implements.
- No UI for clearing a conversation.

## 5. History

- 2026-12-08 — PRD written from the failing import and the author's `TODO: IMPLEMENT LATER`.
- 2026-12-08 — R1 done: `src/app/domain/ports/memory_port.py` restores the four abstract
  methods the adapter implements; `tests/unit/test_memory_port.py` covers the module
  location, the method set and abstract instantiation.
- 2026-12-08 — R2 done: the adapter's import already resolved once R1 restored the port,
  so the run only pinned it — `tests/unit/test_memory_adapter.py` fails on the pre-R1 tree
  and passes now, and `InMemoryMemoryAdapter` is a concrete `MemoryPort`.
- 2026-12-08 — R3 done: `clear_conversation_memory` deletes the thread through
  `InMemorySaver.delete_thread` and verifies the thread reads back empty, and
  `get_conversation_history` now resolves `channel_values["messages"]` — the read that the
  checkpointer actually returns — so a cleared thread is observable instead of always
  `None`.
- 2026-12-08 — R4 done: `test_clear_conversation_memory_isolates_other_threads` seeds two
  threads, clears one and asserts the other still reads back its own messages. The
  adapter needed no change (`InMemorySaver.delete_thread` is per-thread); the requirement
  pins it, and the gate command exits 5 on the tree without the test.
- 2026-12-08 — R5 done: `test_clear_conversation_memory_is_idempotent` clears one thread
  twice and asserts `True` both times. The adapter needed no change
  (`InMemorySaver.delete_thread` accepts an already-dropped thread, verified for a thread
  that never existed), so the requirement pins it; the test fails against a
  non-idempotent adapter, which was demonstrated by a temporary mutation and reverted.
- 2026-12-08 — status set to `Implemented`: the record now says what merged, not what was ready to merge.
- 2026-12-15 — northstar added: five memory-port and thread-clearing guarantees, measured 5/5 with the five unit tests that pin them.
- 2026-12-19 — northstar measured again: 5/5 guarantees hold, no gap found in the harness surface.
- 2026-12-19 — northstar command checks pytest's own exit status as well as the passed count, so a collection or teardown error cannot read as 5/5.
- 2026-12-19 — northstar command captures pytest's exit status inside an `if` so it still prints a number under `set -e`, and tolerates a missing summary with `|| true`.
- 2026-12-19 — evidence re-run block records the literal northstar command instead of a placeholder, so the measurement is copy-paste runnable.
- 2026-12-22 — northstar measured again: 5/5 guarantees hold on the synced base; no dead path or friction found in the harness surface.
- 2026-12-22 — review pass: moved the northstar command into `scripts/northstar/restore-memory-port.sh` so the PRD and both dated evidence files cite one script, and re-ran it under a plain shell and `bash -euo pipefail` to restore the reproducibility claim.
- 2026-12-27 — northstar measured again: 5/5 guarantees hold; the audit found `get_longterm_memory` returned the JSON string `[]` for a user with no memories instead of `None`, fixed test-first (`test_longterm_memory_absent_for_unknown_user_is_none`) and recorded in the dated evidence.
- 2026-12-30 — northstar measured again: 5/5 guarantees hold on the synced base; no dead path or friction found in the harness surface.
- 2026-12-30 — review answered: the northstar now pins all twelve memory-port, thread-clearing and long-term-memory tests (target raised from 5 to 12), the command wording cites one shared script without claiming drift is impossible, and the stored-memory result is documented as returned trimmed.
- 2026-12-30 — review answered again: structured list/object search results are JSON-encoded instead of dropped (pinned by `test_longterm_memory_accepts_structured_search_results`, target raised from 12 to 13), the empty-result wording enumerates the four JSON shapes instead of claiming every shape, and the northstar selects the five parametrised cases with one bare test prefix.
- 2027-01-02 — northstar measured again: 13/13 guarantees hold; the audit found `store_long_term_memory` accepted `metadata` but silently dropped it while returning `True`, fixed test-first (`test_store_long_term_memory_persists_metadata`) so the metadata is stored in the user's memory namespace and read back.
