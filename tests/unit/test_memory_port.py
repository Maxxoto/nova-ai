"""The memory port lives in the domain ports package and matches the adapter."""

import inspect
from abc import ABC
from pathlib import Path


def test_port_resolves_from_domain_ports():
    """The port is importable and is the file under src/app/domain/ports."""
    from app.domain.ports.memory_port import MemoryPort

    assert issubclass(MemoryPort, ABC)
    assert MemoryPort.__abstractmethods__

    resolved = Path(inspect.getfile(MemoryPort)).resolve()
    assert resolved.name == "memory_port.py"
    assert resolved.parent.name == "ports"
    assert resolved.parent.parent.name == "domain"
    assert "legacy" not in resolved.parts


def test_port_declares_the_methods_the_adapter_implements():
    """The abstract method set is exactly the surface InMemoryMemoryAdapter fills."""
    from app.domain.ports.memory_port import MemoryPort

    assert set(MemoryPort.__abstractmethods__) == {
        "get_conversation_history",
        "clear_conversation_memory",
        "get_longterm_memory",
        "store_long_term_memory",
    }

    history_params = list(
        inspect.signature(MemoryPort.get_conversation_history).parameters
    )
    assert history_params[:2] == ["self", "thread_id"]


def test_port_cannot_be_instantiated():
    """An incomplete implementation must not satisfy the port."""
    from app.domain.ports.memory_port import MemoryPort

    try:
        MemoryPort()
    except TypeError:
        return
    raise AssertionError("MemoryPort must stay abstract")
