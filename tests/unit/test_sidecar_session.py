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

import pytest

from app.interfaces.sidecar.envelopes import AskParams, RpcRequest
from app.interfaces.sidecar.server import _ABORT_MARKER, _EPISODIC_CAP_CHARS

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
    # the newest turn and the marker naming what was omitted.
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
    assert "omitted" in block, (
        f"the window silently dropped turns instead of saying so: {block[-120:]!r}"
    )


def test_aborted_turn_is_marked_and_never_restored(tmp_path: Path, monkeypatch) -> None:
    """R4: a stopped turn leaves a marker, never an answer, and is not context.

    Esc lands while the second answer is on the wire. The turn used to vanish
    from the session entirely, so nothing recorded that the user stopped it; and
    an answer that had already been appended was restored by the next process as
    conversation the user rejected. The file is observed directly, and the
    restart is observed the way the model sees it: in the episodic block and in
    the next ask's system prompt.
    """
    first = _server(tmp_path, monkeypatch)
    kept = asyncio.run(_ask(first, "my exam is on Friday", ["cap_a1"], "ans_1"))
    assert kept, "the kept turn must exist before the aborted one is judged"

    streamed: list[str] = []

    async def stream_then_abort(answer_id: str, text: str) -> None:
        streamed.append(text)
        first._abort.set()  # Esc arrives before this turn settles

    # A distinct answer for the stopped turn: with the same offline answer as the
    # kept turn, "the rejected text is absent" would hold for the wrong reason.
    monkeypatch.delenv("RUOXI_OFFLINE", raising=False)
    monkeypatch.setenv("RUOXI_LLM_MOCK", "1")
    first._stream_text = stream_then_abort  # type: ignore[method-assign]
    first._abort.clear()
    stopped = asyncio.run(
        _ask(first, "forget that, show me my notes", ["cap_a2"], "ans_2")
    )
    assert stopped is None, "the aborted turn did not settle as aborted"
    assert streamed, "the stopped answer never streamed, so nothing was rejected"
    stopped_answer = streamed[-1]
    assert stopped_answer != kept, "the stopped answer repeats the kept one"

    session_path = tmp_path / "sessions" / "panel_desktop.json"
    stored = json.loads(session_path.read_text(encoding="utf-8"))
    messages = stored["messages"]
    assert [m["role"] for m in messages] == [
        "user",
        "assistant",
        "user",
        "assistant",
    ], messages

    question, marker = messages[2], messages[3]
    assert question["content"] == "forget that, show me my notes"
    assert question["capture_ids"] == ["cap_a2"], (
        "the aborted turn must still name the captures it carried"
    )
    assert marker["aborted"] is True, (
        f"the aborted turn left no abort marker: {marker}"
    )
    assert stopped_answer not in str(marker["content"]), (
        "the stop marker carries the rejected answer's text"
    )
    assert stopped_answer not in json.dumps(stored, ensure_ascii=False), (
        "the rejected answer was recorded as session text"
    )

    # The shell respawns the brain: the stopped turn must not be offered back.
    restarted = _server(tmp_path, monkeypatch)
    assert list(restarted._turns) == [{"q": "my exam is on Friday", "a": kept}], (
        f"the aborted turn came back as conversation context: {restarted._turns}"
    )

    block = restarted._episodic_block()
    assert "my exam is on Friday" in block, (
        f"the kept turn must still be restored: {block!r}"
    )
    assert "forget that, show me my notes" not in block, (
        f"the aborted question is context again: {block!r}"
    )

    system = asyncio.run(
        restarted._build_messages(
            AskParams(transcript="and what about Thursday?", capture_ids=[])
        )
    )[0]["content"]
    assert "my exam is on Friday" in str(system), (
        "the kept turn must still reach the next ask's prompt"
    )
    assert "forget that, show me my notes" not in str(system), (
        "the aborted turn shaped the next ask's prompt"
    )
    assert stopped_answer not in str(system), (
        "the rejected answer reached the next ask as context"
    )


def test_abort_before_the_turn_starts_is_marked(tmp_path: Path, monkeypatch) -> None:
    """R4, the earliest abort path: Esc lands before `_run_ask` begins.

    The task returned aborted to the shell and wrote nothing, so a restarted
    process had no record that the user stopped a turn. It must leave the same
    marker as every other abort: question and captures kept, no answer text.
    """
    server = _server(tmp_path, monkeypatch)
    server._abort.set()

    asyncio.run(
        server._run_ask(
            1,
            "ans_1",
            AskParams(transcript="show me my notes", capture_ids=["cap_c1"]),
        )
    )

    session_path = tmp_path / "sessions" / "panel_desktop.json"
    assert session_path.exists(), (
        "an ask aborted before it started left no session record at all"
    )
    stored = json.loads(session_path.read_text(encoding="utf-8"))
    question, marker = stored["messages"][-2:]
    assert question["content"] == "show me my notes"
    assert question["capture_ids"] == ["cap_c1"]
    assert marker["aborted"] is True, (
        f"the early abort left no abort marker: {marker}"
    )
    assert marker["content"] == "[aborted by user: no answer]"
    assert list(server._turns) == [], (
        f"the aborted turn entered the in-memory window: {server._turns}"
    )

    restarted = _server(tmp_path, monkeypatch)
    assert list(restarted._turns) == [], (
        f"the aborted turn came back as conversation context: {restarted._turns}"
    )
    assert restarted._episodic_block() == ""


def test_an_abort_before_the_turn_starts_after_a_finished_turn_is_marked(
    tmp_path: Path, monkeypatch
) -> None:
    """R4: the early-abort marker must not be suppressed by the previous turn.

    ``_turn_recorded`` is reset in ``_agent_answer``, which an ask aborted before
    it starts never reaches. After one finished turn the flag stayed True, so
    ``_record_abort`` returned early and the stopped second turn left no record
    at all — the file still held only the first turn.
    """
    server = _server(tmp_path, monkeypatch)
    first = asyncio.run(_ask(server, "my exam is on Friday", ["cap_a1"], "ans_1"))
    assert first, "the finished turn must exist before the early abort is judged"

    server._abort.set()
    asyncio.run(
        server._run_ask(
            2,
            "ans_2",
            AskParams(transcript="show me my notes", capture_ids=["cap_c1"]),
        )
    )

    stored = json.loads(
        (tmp_path / "sessions" / "panel_desktop.json").read_text(encoding="utf-8")
    )
    messages = stored["messages"]
    assert [m["role"] for m in messages] == ["user", "assistant", "user", "assistant"], (
        f"the early abort after a finished turn left no marker: {messages}"
    )
    assert messages[2]["content"] == "show me my notes"
    assert messages[2]["capture_ids"] == ["cap_c1"]
    assert messages[3]["aborted"] is True
    assert messages[3]["content"] == _ABORT_MARKER


def test_a_stale_abort_flag_does_not_mark_the_next_ask(
    tmp_path: Path, monkeypatch
) -> None:
    """The ask lifecycle clears `_abort` before spawning the turn.

    A flag left set by a previous turn must not make the next ask a phantom
    abort; ``_start_ask`` clears it before the task is created.
    """
    server = _server(tmp_path, monkeypatch)
    server._abort.set()  # stale from a previous turn

    request = RpcRequest(
        jsonrpc="2.0",
        id=7,
        method="session.ask",
        params={"transcript": "my exam is on Friday", "capture_ids": ["cap_a1"]},
    )

    async def scenario() -> None:
        await server._start_ask(request)
        assert server._ask_task is not None
        await server._ask_task

    asyncio.run(scenario())

    stored = json.loads(
        (tmp_path / "sessions" / "panel_desktop.json").read_text(encoding="utf-8")
    )
    roles = [m["role"] for m in stored["messages"]]
    assert roles == ["user", "assistant"], (
        f"a stale abort flag marked a completed ask as aborted: {stored}"
    )
    assert stored["messages"][1].get("aborted") is not True
    assert stored["messages"][1]["content"].strip(), (
        "the stale abort flag left an empty assistant message"
    )
    assert _ABORT_MARKER not in stored["messages"][1]["content"], (
        "the stale abort flag suppressed the answer even though no abort landed"
    )


def test_cancelled_turn_is_marked(tmp_path: Path, monkeypatch) -> None:
    """R4, the path Esc actually takes: the ask task is cancelled mid-stream.

    ``session.abort`` cancels the in-flight task, so the turn is torn down inside
    an await and never reaches the end of ``_agent_answer``. The marker has to be
    written from that path too, or the abort that matters most leaves no record.
    """
    server = _server(tmp_path, monkeypatch)
    started = asyncio.Event()

    async def blocking_stream(answer_id: str, text: str) -> None:
        started.set()
        await asyncio.Event().wait()  # never returns; the abort cancels it

    server._stream_text = blocking_stream  # type: ignore[method-assign]

    async def scenario() -> None:
        task = asyncio.create_task(
            server._run_ask(
                1,
                "ans_1",
                AskParams(transcript="show me my notes", capture_ids=["cap_b1"]),
            )
        )
        server._ask_task = task
        await started.wait()
        server._abort.set()
        server._cancel_ask()
        with pytest.raises(asyncio.CancelledError):
            await task

    asyncio.run(scenario())

    stored = json.loads(
        (tmp_path / "sessions" / "panel_desktop.json").read_text(encoding="utf-8")
    )
    question, marker = stored["messages"][-2:]
    assert question["content"] == "show me my notes"
    assert question["capture_ids"] == ["cap_b1"]
    assert marker["aborted"] is True, (
        f"the cancelled turn left no abort marker: {marker}"
    )
    assert "Offline" not in str(marker["content"]), (
        "the cancelled turn recorded answer text"
    )


def test_episodic_window_stops_at_the_first_turn_that_does_not_fit(
    tmp_path: Path, monkeypatch
) -> None:
    """R3: the window is the newest contiguous turns, never a hole in the middle.

    ``_episodic_block`` counted a turn that did not fit and kept scanning older
    turns, so a tiny old turn was rendered right before the newest turn as if
    the two were adjacent, while the large turn between them was missing.
    """
    server = _server(tmp_path, monkeypatch)
    server._turns.append({"q": "oldest question", "a": "old fact"})
    oversized = "detail " * (_EPISODIC_CAP_CHARS // len("detail ") + 50)
    assert len(oversized) > _EPISODIC_CAP_CHARS
    server._turns.append({"q": "middle question", "a": oversized})
    server._turns.append({"q": "newest question", "a": "new fact"})

    block = server._episodic_block()
    assert "newest question" in block, f"the newest turn was lost: {block!r}"
    assert "oldest question" not in block, (
        f"an older turn was kept past a newer turn that did not fit: {block!r}"
    )
    assert "2 older turn(s) omitted" in block, (
        f"both dropped turns must be counted, not only the one that overflowed: {block!r}"
    )
