---
feature: consolidate-session-memory
branch: feat/consolidate-session-memory
base: stage
rfc: docs/rfc/RFC-0006-memory-system.md
surface: telegram
order: 30
depends: []
---

# Consolidate a long session into memory

- **Owner:** Maxxoto
- **Status:** Withdrawn — the Telegram daemon is outside the loop's scope
- **Refs:** `src/app/application/services/agent_loop.py:121`, `:158-181`, `:220-221` ·
  `src/app/infrastructure/memory/consolidation.py:80-90` ·
  `src/app/infrastructure/session/models.py:8-28`

## 1. Problem

The chat daemon (`python -m src.app.main`, the Telegram front door) is supposed to fold a
long conversation into `memory/MEMORY.md` and `memory/HISTORY.md` once the session grows
past the memory window. It never does: the consolidation code reads each message as a
dictionary, but `SessionManager.get_or_create` returns a Pydantic `Session` whose
`messages` are `Message` models (`session/models.py:8-28`), so the first field read raises
`AttributeError` and the exception is swallowed at `agent_loop.py:220-221`.

`agent_loop.py:172` reads the message as a dict:

```python
for m in old_messages:
    if not m.get("content"):
```

Reproduced against the live tree with a 102-message session and a scripted LLM:

```
$ uv run python /tmp/repro_consolidation.py
INFO:app.application.services.agent_loop:Memory consolidation: 77 messages
ERROR:app.application.services.agent_loop:Memory consolidation failed: 'Message' object has no attribute 'get'
HISTORY.md has entry: False
MEMORY.md has fact: False
last_consolidated: 0
```

The same defect sits in the second implementation,
`infrastructure/memory/consolidation.py:80`, which nothing in the live runtime constructs
(`grep -rn "MemoryConsolidator(" src/` → no match; the only construction is
`legacy/archive/src/app/application/services/enhanced_orchestrator.py:65`). Fixing one copy
leaves the other broken, and a run cannot tell from an import which one it is looking at:

```
$ uv run python /tmp/repro_consolidator.py
  File ".../app/infrastructure/memory/consolidation.py", line 80, in consolidate
    if not msg.get("content"):
AttributeError: 'Message' object has no attribute 'get'
```

There is no test for either path — `tests/unit/` holds `test_autonomy_features`,
`test_sidecar`, `test_tool_loop`, `test_memory_adapter`, `test_memory_port` — so a green
gate says nothing about memory.

**Cost:** on the Telegram front door the companion never learns anything past the current
window: the "Known facts about this user" block stays empty forever, and the user repeats
preferences they already gave. Because `last_consolidated` stays `0`, nothing marks the
loss — the log line every five messages reads `Memory consolidation failed` and the
conversation carries on as if memory worked.

## 2. Solution

Read consolidation input through the `Message` model — `role`, `content`, `timestamp`,
`tools_used` — in the one implementation that survives, and have `AgentLoop` delegate to
it instead of carrying its own copy of the prompt. The surviving path keeps the
`last_consolidated` bookkeeping that already exists in `MemoryConsolidator.consolidate`, so
a window is written once, a failed window is retried, and the daemon stops spawning one
consolidation task per message once the session is past the window
(`agent_loop.py:121`).

| Rejected | Reason |
| --- | --- |
| Fix only `agent_loop._consolidate_memory` | Leaves a second, unreachable copy of the same broken prompt that the next contributor will "reuse" |
| Convert `Session.messages` to dicts at the boundary | `Message` is a validating Pydantic model (`min_length=1`, `max_length=50000`); flattening it in the store layer throws away the validation the rest of the app relies on |
| Write memory on every turn instead of on a window | One LLM call per message, and `MEMORY.md` rewritten constantly — the window exists to bound both |
| Read the archive `MemoryConsolidator` from `legacy/` | `legacy/` is archive, not a package the app ships |

## 3. Requirements

The defect below is real and reproduced, but it is on the Telegram daemon — not the
desktop app the loop now builds exclusively (`~/.orca/automations/nova-ai-loop/LOOP.md` *Scope*). Every
requirement is blocked on that scope decision, so the loop queues none of them.

- [ ] R1 — When a session grows past the memory window, consolidation shall append the
  summary to `HISTORY.md` and the update to `MEMORY.md` instead of raising.
  (blocked: out of scope — the Telegram daemon is not the desktop app)
  - Serves: the `AttributeError` above — nothing is ever written today.
  - Gate: `uv run pytest -q tests/unit/test_session_memory_consolidation.py -k writes_memory` → `1 passed`
- [ ] R2 — When the consolidation LLM call fails or returns an unusable payload,
  consolidation shall leave `MEMORY.md`, `HISTORY.md` and `Session.last_consolidated`
  unchanged. (blocked: out of scope — the Telegram daemon is not the desktop app)
  - Serves: a window that was not written must be retried, not marked done.
  - Gate: `uv run pytest -q tests/unit/test_session_memory_consolidation.py -k leaves_state_unchanged` → `1 passed`
- [ ] R3 — When a session is already consolidated up to the window, a further message
  shall not start another consolidation.
  (blocked: out of scope — the Telegram daemon is not the desktop app)
  - Serves: `agent_loop.py:121` starts one LLM task per message once the window is passed.
  - Gate: `uv run pytest -q tests/unit/test_session_memory_consolidation.py -k skips_when_current` → `1 passed`
- [ ] R4 — When the fix lands, no consolidation source shall read a message with
  `.get(`. (blocked: out of scope — the Telegram daemon is not the desktop app)
  - Serves: the two copies of the same defect above.
  - Gate: `! grep -rnE '(^|[^a-z_.])(m|msg)\.get\(' src/app/application/services/agent_loop.py src/app/infrastructure/memory/consolidation.py` → exit 0, no output

### Baseline gate

Every requirement also satisfies the repository gate: `bash ~/.orca/automations/nova-ai-loop/gate.sh`
prints `GATE: PASS`.

## 4. Out of scope

- The CLI's own memory path (`interfaces/cli/app.py:394`, `:471`), which reads `MEMORY.md`
  and writes nothing; giving the CLI a consolidation trigger is a separate feature.
- The shell's RFC-0006 memory store (`shell/src-tauri/src/memory.rs`), a different system.
- Changing the memory window size, the consolidation prompt's wording, or the model used.
- Migrating existing `MEMORY.md` / `HISTORY.md` content.

## 5. History

- 2026-12-08 — PRD written from the reproduced `AttributeError` in both consolidation
  implementations and the absence of any test covering them.
- 2026-12-08 — Withdrawn: the loop now builds the desktop app exclusively
  (`~/.orca/automations/nova-ai-loop/LOOP.md` *Scope*), and this defect lives on the Telegram daemon. The
  evidence stays here so the work is not re-researched if that scope ever widens.
