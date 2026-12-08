"""Panel session persistence: a finished turn must land in the workspace.

R1 of ``docs/prd/remember-the-panel-conversation.md`` — RFC-0007 §4.9 keeps
JSON-file sessions and asks the turn record to carry ``capture_ids`` and
``memory_refs``; the sidecar's in-memory ``deque`` left nothing behind, so a
restarted brain had no thread to continue.
"""

from __future__ import annotations

import asyncio
import io
import json
from pathlib import Path

from app.interfaces.sidecar.envelopes import AskParams

_HITS = [
    {
        "id": "mem_01H",
        "kind": "semantic",
        "created": "2026-09-30T08:00:00Z",
        "snippet": "The user's exam is on Friday",
        "source_refs": ["cap_9"],
    },
    {
        "id": "mem_02H",
        "kind": "procedural",
        "created": "2026-09-29T08:00:00Z",
        "snippet": "prefers a short first answer",
        "source_refs": [],
    },
]


def _server(tmp_path: Path, monkeypatch, hits: list[dict[str, object]] | None = None):
    """An offline server: no network, deterministic answer, memory hits injected."""
    from app.interfaces.sidecar.server import SidecarServer

    monkeypatch.setenv("RUOXI_WORKSPACE", str(tmp_path))
    monkeypatch.setenv("RUOXI_OFFLINE", "1")
    monkeypatch.delenv("RUOXI_LLM_MOCK", raising=False)

    server = SidecarServer(io.StringIO(), io.StringIO())

    async def fake_upstream(method: str, params: dict[str, object]) -> dict[str, object]:
        if method == "memory.search":
            return {"result": _HITS if hits is None else hits}
        return {"result": {}}

    server._request_upstream = fake_upstream  # type: ignore[method-assign]

    async def fake_stream(answer_id: str, text: str) -> None:
        return None

    server._stream_text = fake_stream  # type: ignore[method-assign]
    return server


async def _ask(server, transcript: str, capture_ids: list[str], answer_id: str) -> str | None:
    return await server._agent_answer(
        AskParams(transcript=transcript, capture_ids=capture_ids), answer_id
    )


def test_turn_is_written(tmp_path: Path, monkeypatch) -> None:
    """R1: a completed turn is appended with its question, answer and ids."""
    server = _server(tmp_path, monkeypatch)

    first = asyncio.run(_ask(server, "my exam is on Friday", ["cap_a1"], "ans_1"))
    assert first, "the offline answer must exist before its turn can be recorded"

    session_path = tmp_path / "sessions" / "panel_desktop.json"
    assert session_path.exists(), (
        f"a finished turn left no session file in the workspace: "
        f"{sorted(p.name for p in tmp_path.iterdir())}"
    )

    stored = json.loads(session_path.read_text(encoding="utf-8"))
    assert stored["key"] == "panel:desktop"

    # Append, not overwrite: a second finished turn keeps the first.
    asyncio.run(_ask(server, "and Thursday?", ["cap_a2"], "ans_2"))

    stored = json.loads(session_path.read_text(encoding="utf-8"))
    messages = stored["messages"]
    assert [m["role"] for m in messages] == [
        "user",
        "assistant",
        "user",
        "assistant",
    ], messages

    question, answer = messages[0], messages[1]
    assert question["content"] == "my exam is on Friday"
    assert question["capture_ids"] == ["cap_a1"]
    assert answer["content"] == first, "the recorded answer must be the answer sent"
    assert answer["memory_refs"] == ["mem_01H", "mem_02H"], (
        "the turn must carry the memory ids the answer was allowed to cite"
    )

    later = messages[2]
    assert later["content"] == "and Thursday?"
    assert later["capture_ids"] == ["cap_a2"], (
        "each turn carries its own captures, not the previous turn's"
    )
    assert messages[3]["memory_refs"] == ["mem_01H", "mem_02H"]


def test_restart_keeps_the_thread(tmp_path: Path, monkeypatch) -> None:
    """R2: the next process starts with the turn the previous one finished."""
    first = _server(tmp_path, monkeypatch)
    answer = asyncio.run(_ask(first, "my exam is on Friday", ["cap_a1"], "ans_1"))
    assert answer, "the offline answer must exist before the restart can keep it"
    assert (tmp_path / "sessions" / "panel_desktop.json").exists(), (
        "R1 must have written the turn the restart is supposed to read"
    )

    # The shell respawns the brain: a new process over the same workspace.
    restarted = _server(tmp_path, monkeypatch)

    block = restarted._episodic_block()
    assert "Recent conversation (context only):" in block, (
        f"the restarted sidecar offered no thread: {block!r}"
    )
    assert "User: my exam is on Friday" in block
    assert f"Ruoxi: {answer}" in block, (
        "the restored turn lost the answer the previous process finished"
    )

    # The thread has to reach the model, not only the block helper.
    system = asyncio.run(
        restarted._build_messages(
            AskParams(transcript="and what about Thursday?", capture_ids=[])
        )
    )[0]["content"]
    assert "my exam is on Friday" in str(system), (
        "the restored thread never reached the next ask's system prompt"
    )


def test_episodic_window_is_bounded_and_whole(tmp_path: Path, monkeypatch) -> None:
    """R3: the window is bounded by characters and never cuts an answer.

    RFC-0007 §4.2 gives the episodic layer a soft cap of ~1200 tokens, and
    §4.2's trimming is layer-specific. The window used to keep six turns of any
    size and cut each answer at 400 characters, so the model read a sentence
    that stopped mid-word as a finished answer.
    """
    server = _server(tmp_path, monkeypatch)

    answers: dict[str, str] = {}
    for index in range(6):
        question = f"question {index}"
        # Long enough that six turns blow the cap: ~1300 characters each.
        answer = f"answer {index} " + "detail " * 190
        answers[question] = answer.strip()
        server._turns.append({"q": question, "a": answers[question]})

    block = server._episodic_block()
    assert "Recent conversation (context only):" in block, (
        f"the window did not render at all: {block!r}"
    )

    # Bounded in characters, not only in turns: ~1200 tokens plus the header,
    # the newest turn and the marker naming what did not fit.
    assert len(block) <= 5000, (
        f"the episodic window is unbounded in size: {len(block)} characters for "
        f"{len(server._turns)} turns"
    )

    # The newest turn survives whole — the answer verbatim, not a prefix.
    assert answers["question 5"] in block, (
        "the newest answer was cut instead of kept whole"
    )

    # Older turns are dropped entire, so no truncated fragment of one survives.
    assert "question 0" not in block, (
        "the oldest turn was dropped only in part; a fragment is read as a turn"
    )

    # Whatever did fit is a whole turn: every rendered answer is one we stored.
    rendered = [
        line[len("Ruoxi: ") :]
        for line in block.split("\n")
        if line.startswith("Ruoxi: ")
    ]
    assert rendered, "the window rendered no answer at all"
    assert all(text in answers.values() for text in rendered), (
        f"a rendered answer is a truncated fragment: "
        f"{[text[-40:] for text in rendered if text not in answers.values()]}"
    )

    # A dropped turn is named, so a missing thread is never read as an empty one.
    assert "did not fit" in block, (
        f"the window silently dropped turns instead of saying so: {block[-120:]!r}"
    )
