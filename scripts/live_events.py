"""Structured live-conversation events shared by the agent and room client.

The LiveKit agent publishes small JSON packets on the ``ruoxi.live`` data
topic; the room client turns them into ``LIVE_TURN`` / ``LIVE_PHASE`` stderr
lines, which the Rust shell forwards to the panel as ``live:turn`` /
``live:phase``. Pure stdlib so the repository gate exercises the mapping
without installing LiveKit.
"""

from __future__ import annotations

import json
import re
import time
from typing import Any, Mapping

DATA_TOPIC = "ruoxi.live"
VALID_PHASES = ("listening", "thinking", "speaking")
VALID_ROLES = ("user", "assistant")
_CITATION = re.compile(r"\[((?:cap|mem)_[A-Za-z0-9]+)\]")


def _now_ms() -> int:
    return int(time.time() * 1000)


def _content_text(content: Any) -> str:
    if isinstance(content, str):
        return content
    if isinstance(content, (list, tuple)):
        parts: list[str] = []
        for part in content:
            if isinstance(part, str):
                parts.append(part)
            elif isinstance(part, Mapping) and part.get("type") == "text":
                parts.append(str(part.get("text") or ""))
            elif hasattr(part, "text"):
                parts.append(str(getattr(part, "text") or ""))
        return "".join(parts)
    if hasattr(content, "text"):
        return str(getattr(content, "text") or "")
    return ""


def _item_text(item: Any) -> str:
    text_content = getattr(item, "text_content", None)
    if callable(text_content):
        try:
            text_content = text_content()
        except TypeError:
            text_content = None
    if text_content is not None:
        return _content_text(text_content)
    return _content_text(getattr(item, "content", None))


def turn_event(
    role: str,
    text: str,
    *,
    at: int | None = None,
    citations: list[str] | None = None,
) -> dict[str, Any] | None:
    role = str(role or "").strip().lower()
    clean = str(text or "").strip()
    if role not in VALID_ROLES or not clean:
        return None
    payload: dict[str, Any] = {
        "type": "turn",
        "role": role,
        "text": clean,
        "at": _now_ms() if at is None else int(at),
    }
    if role == "assistant":
        found = citations if citations is not None else _CITATION.findall(clean)
        unique: list[str] = []
        for value in found:
            label = str(value).strip()
            if label and label not in unique:
                unique.append(label)
        if unique:
            payload["citations"] = unique
    return payload


def phase_event(phase: str) -> dict[str, Any] | None:
    value = str(phase or "").strip().lower()
    if value not in VALID_PHASES:
        return None
    return {"type": "phase", "phase": value}


def transcript_event(event: Any) -> dict[str, Any] | None:
    """Map LiveKit's ``user_input_transcribed`` event to a final user turn."""
    if not getattr(event, "is_final", False):
        return None
    at = getattr(event, "created_at", None)
    at_ms = int(float(at) * 1000) if isinstance(at, (int, float)) else None
    return turn_event("user", getattr(event, "transcript", ""), at=at_ms)


def conversation_item_event(item: Any) -> dict[str, Any] | None:
    """Map an added assistant chat item to its final readable text turn."""
    role = str(getattr(item, "role", "") or "").strip().lower()
    if role != "assistant":
        return None
    at = getattr(item, "created_at", None)
    at_ms = int(float(at) * 1000) if isinstance(at, (int, float)) else None
    return turn_event("assistant", _item_text(item), at=at_ms)


def agent_state_event(event: Any) -> dict[str, Any] | None:
    """Map LiveKit agent state changes onto the panel's three live phases."""
    state = str(getattr(event, "new_state", "") or "").strip().lower()
    if state in ("idle", "listening"):
        return phase_event("listening")
    if state in ("thinking", "initializing"):
        return phase_event("thinking")
    if state == "speaking":
        return phase_event("speaking")
    return None


def encode_event(payload: Mapping[str, Any]) -> bytes:
    return json.dumps(dict(payload), separators=(",", ":")).encode("utf-8")


def parse_agent_packet(raw: Any, *, topic: str | None = None) -> tuple[str, dict[str, Any]] | None:
    """Return ``(stderr_prefix, payload)`` for a packet received in the room.

    Returns ``None`` for another topic, malformed bytes, or an event the shell
    would refuse, so untrusted room data cannot reach the stderr protocol.
    """
    if topic is not None and topic and topic != DATA_TOPIC:
        return None
    if isinstance(raw, (bytes, bytearray)):
        try:
            raw = raw.decode("utf-8")
        except UnicodeDecodeError:
            return None
    if isinstance(raw, str):
        try:
            message = json.loads(raw)
        except json.JSONDecodeError:
            return None
    elif isinstance(raw, Mapping):
        message = dict(raw)
    else:
        return None
    kind = str(message.get("type") or "").strip().lower()
    if kind == "turn":
        payload = turn_event(
            str(message.get("role") or ""),
            str(message.get("text") or ""),
            at=message.get("at") if isinstance(message.get("at"), int) else None,
            citations=message.get("citations") if isinstance(message.get("citations"), list) else None,
        )
        if payload is None:
            return None
        # Keep packet payload clean and bounded to the fields the shell emits.
        clean = {key: payload[key] for key in ("role", "text", "at", "citations") if key in payload}
        return ("LIVE_TURN", clean)
    if kind == "phase":
        payload = phase_event(str(message.get("phase") or ""))
        if payload is None:
            return None
        return ("LIVE_PHASE", {"phase": payload["phase"]})
    return None
