"""Live event mapping between the LiveKit agent and the shell protocol.

Pure host-side checks: no LiveKit install, no network. The agent's events map
to user/assistant turns and listening/thinking/speaking phases; malformed room
packets are dropped before they can reach the panel.
"""

from __future__ import annotations

import importlib.util
import json
import sys
from pathlib import Path
from types import SimpleNamespace

REPO = Path(__file__).resolve().parents[2]
PATH = REPO / "scripts" / "live_events.py"
SPEC = importlib.util.spec_from_file_location("ruoxi_live_events", PATH)
assert SPEC is not None and SPEC.loader is not None
live_events = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = live_events
SPEC.loader.exec_module(live_events)


def test_transcript_and_conversation_events_become_turns() -> None:
    partial = SimpleNamespace(is_final=False, transcript="hel")
    assert live_events.transcript_event(partial) is None
    final = SimpleNamespace(is_final=True, transcript="  Hello Ruoxi  ", created_at=1.7)
    user = live_events.transcript_event(final)
    assert user == {
        "type": "turn",
        "role": "user",
        "text": "Hello Ruoxi",
        "at": 1700,
    }

    message = SimpleNamespace(
        role="assistant",
        text_content=["The gap is 8px ", "[mem_COLD] [cap_01M9F] [mem_FAKE]"],
        created_at=1.71,
    )
    assistant = live_events.conversation_item_event(message)
    assert assistant is not None
    assert assistant["role"] == "assistant"
    assert assistant["text"].startswith("The gap is 8px")
    assert assistant["citations"] == ["mem_COLD", "cap_01M9F", "mem_FAKE"]
    assert live_events.conversation_item_event(SimpleNamespace(role="user", content="hi")) is None
    assert live_events.conversation_item_event(SimpleNamespace(role="assistant", content="  ")) is None


def test_agent_states_map_to_live_phases() -> None:
    def phase(state: str):
        event = live_events.agent_state_event(SimpleNamespace(new_state=state))
        return None if event is None else event["phase"]

    assert phase("idle") == "listening"
    assert phase("listening") == "listening"
    assert phase("thinking") == "thinking"
    assert phase("initializing") == "thinking"
    assert phase("speaking") == "speaking"
    assert phase("away") is None


def test_room_packets_are_validated_before_reaching_the_stderr_protocol() -> None:
    raw = json.dumps({"type": "turn", "role": "assistant", "text": "Done [cap_1]", "at": 5})
    assert live_events.parse_agent_packet(raw, topic="ruoxi.live") == (
        "LIVE_TURN",
        {"role": "assistant", "text": "Done [cap_1]", "at": 5, "citations": ["cap_1"]},
    )
    assert live_events.parse_agent_packet(
        {"type": "phase", "phase": "speaking"}, topic="ruoxi.live"
    ) == ("LIVE_PHASE", {"phase": "speaking"})
    assert live_events.parse_agent_packet(raw, topic="other") is None
    assert live_events.parse_agent_packet(raw, topic="") is None
    assert live_events.parse_agent_packet(b"not json", topic="ruoxi.live") is None
    assert live_events.parse_agent_packet(
        {"type": "turn", "role": "system", "text": "nope"}, topic="ruoxi.live"
    ) is None
    assert live_events.parse_agent_packet(
        {"type": "phase", "phase": "away"}, topic="ruoxi.live"
    ) is None
