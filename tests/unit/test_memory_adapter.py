"""The in-memory adapter imports, fills MemoryPort, and clears a thread it is asked to."""

import inspect
import json
from pathlib import Path

import pytest

from langgraph.checkpoint.base import empty_checkpoint
from langgraph.checkpoint.memory import InMemorySaver
from langgraph.store.memory import InMemoryStore

from app.adapters.memory.in_memory_adapter import InMemoryMemoryAdapter

MESSAGES = [
    {"role": "system", "content": "be brief"},
    {"role": "user", "content": "my address is Jakarta"},
]


def build_adapter() -> tuple[InMemoryMemoryAdapter, InMemorySaver]:
    """Build a real in-memory adapter, returning its checkpointer for seeding."""
    saver = InMemorySaver()
    adapter = InMemoryMemoryAdapter(
        llm_client=object(),
        thread_memory_saver=saver,
        longterm_memory_store=InMemoryStore(),
    )
    return adapter, saver


def seed_thread(saver: InMemorySaver, thread_id: str, messages) -> None:
    """Write one thread's messages the way a running graph would."""
    checkpoint = empty_checkpoint()
    checkpoint["channel_values"] = {"messages": messages}
    checkpoint["channel_versions"] = {"messages": 1}
    saver.put(
        {"configurable": {"thread_id": thread_id, "checkpoint_ns": ""}},
        checkpoint,
        {"source": "input", "step": 0},
        {"messages": 1},
    )


def test_adapter_module_imports():
    """Importing the adapter must not raise, so every caller can build it."""
    from app.adapters.memory.in_memory_adapter import InMemoryMemoryAdapter

    resolved = Path(inspect.getfile(InMemoryMemoryAdapter)).resolve()
    assert resolved.name == "in_memory_adapter.py"
    assert resolved.parent.name == "memory"
    assert resolved.parent.parent.name == "adapters"
    assert "legacy" not in resolved.parts


def test_adapter_is_a_concrete_memory_port():
    """The adapter must fill every abstract method the port declares."""
    from app.adapters.memory.in_memory_adapter import InMemoryMemoryAdapter
    from app.domain.ports.memory_port import MemoryPort

    assert issubclass(InMemoryMemoryAdapter, MemoryPort)
    assert InMemoryMemoryAdapter.__abstractmethods__ == frozenset()


async def test_clear_conversation_memory_clears_thread():
    """A cleared thread must read back empty, not the history it was told to forget."""
    adapter, saver = build_adapter()
    seed_thread(saver, "thread-to-clear", MESSAGES)

    assert await adapter.get_conversation_history("thread-to-clear") == MESSAGES

    assert await adapter.clear_conversation_memory("thread-to-clear") is True
    assert await adapter.get_conversation_history("thread-to-clear") is None


async def test_clear_conversation_memory_isolates_other_threads():
    """Clearing one thread must leave every other thread's history intact."""
    adapter, saver = build_adapter()
    other_messages = [{"role": "user", "content": "keep this thread"}]
    seed_thread(saver, "thread-to-clear", MESSAGES)
    seed_thread(saver, "thread-to-keep", other_messages)

    assert await adapter.clear_conversation_memory("thread-to-clear") is True

    assert await adapter.get_conversation_history("thread-to-clear") is None
    assert await adapter.get_conversation_history("thread-to-keep") == other_messages


async def test_clear_conversation_memory_is_idempotent():
    """Clearing twice must succeed both times, so a caller's retry cannot fail."""
    adapter, saver = build_adapter()
    seed_thread(saver, "thread-to-clear", MESSAGES)

    assert await adapter.clear_conversation_memory("thread-to-clear") is True
    assert await adapter.get_conversation_history("thread-to-clear") is None

    assert await adapter.clear_conversation_memory("thread-to-clear") is True
    assert await adapter.get_conversation_history("thread-to-clear") is None


async def test_longterm_memory_absent_for_unknown_user_is_none():
    """A user with no stored memories must read back None, not an empty result."""
    adapter, _ = build_adapter()

    assert await adapter.get_longterm_memory("user-with-no-memories") is None


async def test_longterm_memory_returns_stored_memories_string():
    """A user who does have memories must read back the trimmed result string."""
    adapter, _ = build_adapter()
    stored = '[{"kind": "profile", "text": "my address is Jakarta"}]'

    class FakeSearch:
        async def ainvoke(self, *args, **kwargs):
            return f"  {stored}  "

    adapter.search_memory_tool = FakeSearch()

    assert await adapter.get_longterm_memory("user-with-memories") == stored


@pytest.mark.parametrize("empty_result", ["[]", "null", "{}", "", "[ ]"])
async def test_longterm_memory_empty_results_are_none(empty_result):
    """Each empty shape the adapter treats as no memories must read back None."""
    adapter, _ = build_adapter()

    class FakeSearch:
        async def ainvoke(self, *args, **kwargs):
            return empty_result

    adapter.search_memory_tool = FakeSearch()

    assert await adapter.get_longterm_memory("user-with-empty-memories") is None


async def test_longterm_memory_accepts_structured_search_results():
    """A list or object from the search tool must not be silently dropped."""
    adapter, _ = build_adapter()

    for structured in (
        [{"kind": "profile", "text": "my address is Jakarta"}],
        {"kind": "profile", "text": "my address is Jakarta"},
    ):

        class FakeSearch:
            async def ainvoke(self, *args, **kwargs):
                return structured

        adapter.search_memory_tool = FakeSearch()
        memory = await adapter.get_longterm_memory("user-with-structured-memories")
        assert memory is not None
        assert json.loads(memory) == structured


async def test_store_long_term_memory_persists_metadata():
    """Metadata passed to store_long_term_memory must be stored, not silently dropped."""
    adapter, _ = build_adapter()
    metadata = {"source": "panel", "conversation": "thread-1"}

    assert (
        await adapter.store_long_term_memory(
            "user-with-metadata", "prefers brief answers", metadata=metadata
        )
        is True
    )

    items = adapter.lt_memory.search(("memories", "user-with-metadata"))
    assert len(items) == 1
    assert items[0].value == {
        "content": "prefers brief answers",
        "metadata": metadata,
    }

    memory = await adapter.get_longterm_memory("user-with-metadata")
    assert memory is not None
    stored = json.loads(memory)
    assert stored[0]["value"] == {
        "content": "prefers brief answers",
        "metadata": metadata,
    }
