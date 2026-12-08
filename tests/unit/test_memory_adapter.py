"""The in-memory adapter imports and is a concrete implementation of MemoryPort."""

import inspect
from pathlib import Path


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
