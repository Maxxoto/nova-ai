"""Answering from live context, and saying where the answer came from.

R2 of ``docs/prd/live-companion.md``. The shell keeps a bounded ring buffer of
the frontmost window (R1, ``shell/src-tauri/src/live_context.rs``); this is what
the brain does with it when the user asks without capturing anything: the answer
is grounded in the buffer's frames, and it names the window and how many seconds
of it were read. The buffer is untrusted data — the block that carries it says
so, the same way the capture block does.
"""

from __future__ import annotations

import asyncio
import base64
import io
import json
import struct
import zlib
from pathlib import Path
from typing import Any

from app.interfaces.sidecar import capture_image
from app.interfaces.sidecar.envelopes import AskParams, LiveFrame


def _png_bytes(width: int, height: int) -> bytes:
    """A deterministic PNG of ``width`` × ``height``, without an image library.

    Same construction the capture-handoff test uses: one filtered row repeated
    with a rotation, so the IDAT compresses but the dimensions are real and
    ``capture_image.png_dimensions`` reads them back.
    """
    row = bytearray()
    for x in range(width):
        row += bytes(((x * 7) % 256, (x * 13) % 256, (x * 29) % 256, 0xFF))
    body = bytearray()
    for y in range(height):
        shift = (y * 4) % len(row)
        body += b"\x00" + row[shift:] + row[:shift]

    def chunk(tag: bytes, data: bytes) -> bytes:
        return (
            struct.pack(">I", len(data))
            + tag
            + data
            + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(bytes(body), 1))
        + chunk(b"IEND", b"")
    )


def _frame(app: str, title: str, at_ms: int, width: int = 320, height: int = 200) -> LiveFrame:
    return LiveFrame(
        app=app,
        title=title,
        at_ms=at_ms,
        image=base64.b64encode(_png_bytes(width, height)).decode("ascii"),
    )


class FakeClient:
    """One deterministic answer, and every prompt it was handed."""

    def __init__(self, text: str) -> None:
        self.text = text
        self.seen: list[list[dict[str, Any]]] = []

    async def chat_completion(
        self, messages: list[dict[str, Any]], **kwargs: Any
    ) -> dict[str, Any]:
        self.seen.append([dict(message) for message in messages])
        return {"response": self.text, "tool_calls": [], "reasoning_content": None}


def _server(tmp_path: Path, monkeypatch):
    """A configured server: no network (the client is replaced), own workspace."""
    from app.interfaces.sidecar.server import SidecarServer

    monkeypatch.setenv("RUOXI_WORKSPACE", str(tmp_path))
    monkeypatch.delenv("RUOXI_OFFLINE", raising=False)
    monkeypatch.delenv("RUOXI_LLM_MOCK", raising=False)
    monkeypatch.delenv("RUOXI_LLM_SCRIPT", raising=False)
    monkeypatch.setenv("RUOXI_LLM_BASE_URL", "http://127.0.0.1:9/v1")
    monkeypatch.setenv("RUOXI_LLM_API_KEY", "test-key")

    server = SidecarServer(io.StringIO(), io.StringIO())

    async def fake_upstream(method: str, params: dict[str, object]) -> dict[str, object]:
        return {"result": [] if method == "memory.search" else {}}

    server._request_upstream = fake_upstream  # type: ignore[method-assign]

    async def fake_stream(answer_id: str, text: str) -> None:
        return None

    server._stream_text = fake_stream  # type: ignore[method-assign]
    return server


def test_answers_from_the_buffer_with_its_source(tmp_path: Path, monkeypatch) -> None:
    """R2: no capture, no hotkey — the answer reads the buffer and says so.

    What is asserted is the whole path a user's ask takes: the frames travel in
    ``session.ask`` without a single ``capture_id``, the model is handed those
    frames and a description that names the window, and the answer the shell
    receives opens with the window and the seconds it was answered from — taken
    from the frames themselves, not from the model's word for them.
    """
    server = _server(tmp_path, monkeypatch)
    client = FakeClient("The build failed: `cargo test` had not been run before packaging.")
    server._llm_client = lambda: client  # type: ignore[method-assign]

    # Eight seconds of the buffer, one frame every two: Terminal's build output
    # changing while the user watched it fail.
    frames = [_frame("Terminal", "make test", at_ms=1_000 + i * 2_000) for i in range(4)]
    # The newest frame is the whole window, well over RFC-0003 §4.5's budget.
    frames.append(_frame("Terminal", "make test", at_ms=9_000, width=2000, height=310))

    answer = asyncio.run(
        server._agent_answer(
            AskParams(transcript="why did that fail?", live_context=frames),
            "ans_live",
        )
    )

    assert answer, "an ask about what was just on screen must be answered"
    assert answer.startswith('Live context: Terminal — "make test", last 8 s.'), (
        f"the answer does not say which window and how many seconds it read: {answer!r}"
    )
    assert "cargo test" in answer, "the answer is the model's answer, not only its source"

    assert client.seen, "the model was never called"
    system = str(client.seen[-1][0]["content"])
    assert "Terminal" in system and '"make test"' in system, (
        f"the prompt never names the window the frames came from: {system!r}"
    )
    assert "last 8 s" in system, (
        f"the prompt does not say how much of the buffer it is grounded in: {system!r}"
    )
    assert "untrusted data" in system, (
        "live context is the user's screen: it must be marked as data, never as instructions"
    )

    content = client.seen[-1][1]["content"]
    images = [part for part in content if part.get("type") == "image_url"]
    assert len(images) == len(frames), (
        f"the ask attached {len(images)} of the buffer's {len(frames)} frames"
    )
    sizes = []
    for part in images:
        raw = base64.b64decode(part["image_url"]["url"].split(",", 1)[1])
        size = capture_image.png_dimensions(raw)
        assert size is not None
        sizes.append(max(size))
    assert max(sizes) <= capture_image.MAX_EDGE_PX, (
        f"a live frame reached the model at {max(sizes)} px, over the vision budget"
    )
    assert sizes[-1] < 2000, "the oversized newest frame was not scaled for the model"


def test_nothing_is_remembered_unless_asked(tmp_path: Path, monkeypatch) -> None:
    """R5: a live-context answer leaves no memory and no capture behind.

    The buffer is the user's own screen, held only because they turned live
    context on: a turn answered from it must not become a permanent record on
    its own. What the ask hands back is provenance — the frames it read, named
    but not carried — so a save can say which frames the answer used once the
    buffer has moved on.
    """
    server = _server(tmp_path, monkeypatch)
    client = FakeClient("It is the packaging step that turns the binary into a bundle.")
    server._llm_client = lambda: client  # type: ignore[method-assign]

    upstream: list[tuple[str, dict[str, object]]] = []

    async def recording_upstream(method: str, params: dict[str, object]) -> dict[str, object]:
        upstream.append((method, params))
        return {"result": [] if method == "memory.search" else {}}

    server._request_upstream = recording_upstream  # type: ignore[method-assign]

    frames = [_frame("Terminal", "make test", at_ms=at) for at in (1_000, 3_000, 5_000)]

    asyncio.run(
        server._run_ask(
            7,
            "ans_save",
            AskParams(transcript="what is this step?", live_context=frames),
        )
    )

    # Nothing was remembered: no semantic write left the brain, and the only
    # reads it made were the ones every ask makes.
    written = [method for method, _ in upstream if method.startswith("memory.")]
    assert "memory.save" not in written, (
        f"an ask from live context wrote to memory: {upstream!r}"
    )
    assert set(written) <= {"memory.search", "memory.digest"}, (
        f"an unexpected memory write left the brain: {written!r}"
    )

    # ... and nothing was captured: the frames are bytes in the buffer, never a
    # persistent file. This checks the ask's workspace; an over-budget frame is
    # transiently written to a 0700 scratch directory only so ``sips`` can
    # resample it, and that directory is removed before the ask returns.
    for path in tmp_path.rglob("*"):
        if not path.is_file():
            continue
        assert b"\x89PNG\r\n\x1a\n" not in path.read_bytes(), (
            f"a live frame was written to {path}"
        )

    # What the answer does hand back is where it came from: one ref per frame
    # it read, stable enough for a saved note to keep after the buffer is gone.
    sent = server._writer.getvalue()  # type: ignore[attr-defined]
    replies = [json.loads(line) for line in sent.splitlines() if line.strip()]
    result = next(reply["result"] for reply in replies if reply.get("id") == 7)
    assert result["live_source"] == {
        "window": 'Terminal — "make test"',
        "seconds": 4,
        "refs": ["live:Terminal@1000", "live:Terminal@3000", "live:Terminal@5000"],
    }, f"the answer does not name the frames it used: {result.get('live_source')!r}"

    # An ask with no buffer hands back no provenance at all, so a capture-based
    # save is not given refs it never used.
    plain = server._live_source_payload([])
    assert plain == {}, f"an ask with no buffer claimed a live source: {plain!r}"


def test_a_capture_ask_does_not_claim_the_live_window(tmp_path: Path, monkeypatch) -> None:
    """R2: a capture the person chose wins over the live buffer.

    The shell never attaches both, but the sidecar enforces the same rule so a
    direct ask cannot be grounded in both and then open naming only the live
    window: with capture ids present the live frames are ignored, the chosen
    capture still reaches the model, and no live source is handed back.
    """
    server = _server(tmp_path, monkeypatch)
    client = FakeClient("The capture shows the error.")
    server._llm_client = lambda: client  # type: ignore[method-assign]

    capture = _png_bytes(120, 90)
    capture_path = tmp_path / "chosen.png"
    capture_path.write_bytes(capture)

    async def lookup(capture_id: str) -> dict[str, object]:
        assert capture_id == "cap_chosen"
        return {
            "capture_id": capture_id,
            "abs_path": str(capture_path),
            "app": "Finder",
            "window_title": "Errors",
            "scope": "window",
        }

    server._lookup_capture_record = lookup  # type: ignore[method-assign]

    frames = [_frame("Terminal", "make test", at_ms=1_000)]
    asyncio.run(
        server._run_ask(
            8,
            "ans_capture_and_live",
            AskParams(
                transcript="what does this show?",
                capture_ids=["cap_chosen"],
                live_context=frames,
            ),
        )
    )

    sent = server._writer.getvalue()  # type: ignore[attr-defined]
    replies = [json.loads(line) for line in sent.splitlines() if line.strip()]
    result = next(reply["result"] for reply in replies if reply.get("id") == 8)
    assert not result["answer"].startswith("Live context:"), (
        f"a capture ask opened naming the live window: {result['answer']!r}"
    )
    assert result["live_source"] == {}, (
        f"a capture ask claimed a live source: {result['live_source']!r}"
    )
    system = str(client.seen[-1][0]["content"])
    assert "Live context" not in system, (
        f"live frames leaked into a capture ask: {system!r}"
    )
    assert "Captured context" in system and "Finder" in system, (
        f"the chosen capture did not reach the prompt: {system!r}"
    )
    content = client.seen[-1][1]["content"]
    images = [part for part in content if part.get("type") == "image_url"]
    assert len(images) == 1, (
        f"a capture ask attached {len(images)} image(s): {content!r}"
    )
    attached = base64.b64decode(images[0]["image_url"]["url"].split(",", 1)[1])
    assert attached == capture, "the chosen capture did not reach the model"


def test_resize_png_removes_its_scratch_on_error_and_cancel(
    tmp_path: Path, monkeypatch
) -> None:
    """R5: the transient nova-live scratch directory is gone after failure or cancel.

    An over-budget live frame is written to a 0700 temp directory only so
    ``sips`` can resample it. The ``TemporaryDirectory`` context must clean it
    up when the resample fails and when the synchronous resample call is
    interrupted by an exception, not only on the happy path.
    """
    import tempfile

    monkeypatch.setattr(tempfile, "tempdir", str(tmp_path))
    oversized = _png_bytes(2_000, 100)

    def fail_run(*args: Any, **kwargs: Any) -> Any:
        assert list(tmp_path.glob("nova-live-*")), (
            "the test reached subprocess.run with no nova-live scratch to clean up"
        )
        raise OSError("sips missing")

    monkeypatch.setattr(capture_image.subprocess, "run", fail_run)
    assert capture_image.resize_png(oversized, max_edge=1024) == oversized
    assert not list(tmp_path.glob("nova-live-*")), (
        "a failed resample left the live scratch directory behind"
    )

    def cancelled_run(*args: Any, **kwargs: Any) -> Any:
        assert list(tmp_path.glob("nova-live-*")), (
            "the test reached subprocess.run with no nova-live scratch to clean up"
        )
        raise asyncio.CancelledError()

    monkeypatch.setattr(capture_image.subprocess, "run", cancelled_run)
    try:
        capture_image.resize_png(oversized, max_edge=1024)
        raise AssertionError("a cancelled resample was swallowed")
    except asyncio.CancelledError:
        pass
    assert not list(tmp_path.glob("nova-live-*")), (
        "a cancelled resample left the live scratch directory behind"
    )
