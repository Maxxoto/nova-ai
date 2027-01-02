"""R5 of `docs/prd/live-conversation.md`: when the user speaks while Ruoxi is
speaking, playback stops within 200 ms, queued and late TTS chunks are
discarded, and the active sidecar turn is aborted.

No LiveKit install and no network: a fake TTS stream and fake LiveKit session
stand in at the SDK boundary, while the shipping barge-in controller runs
against the real `SidecarBrainClient` over stdio to prove the active
`session.ask` is aborted through the sidecar's `session.abort` method.
"""

from __future__ import annotations

import asyncio
import importlib.util
import os
import sys
import time
import types
from pathlib import Path
from types import SimpleNamespace

REPO = Path(__file__).resolve().parents[2]


def _load(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, path)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


live_brain = _load("ruoxi_live_brain_r5", REPO / "scripts" / "live_brain.py")
live_barge_in = _load(
    "ruoxi_live_barge_in_r5", REPO / "scripts" / "live_barge_in.py"
)

# The sidecar answers the ask with one token, then waits for `session.abort`
# and deliberately delays that response by 0.5 s. Playback must stop before
# the abort round-trip completes; the marker records that the abort arrived.
FAKE_SIDECAR = """
import json, sys, time
marker = sys.argv[1]
ask_id = None
for line in sys.stdin:
    if not line.strip():
        continue
    msg = json.loads(line)
    method = msg.get("method")
    mid = msg.get("id")
    if method == "session.ask":
        ask_id = mid
        print(json.dumps({"jsonrpc": "2.0", "method": "agent.token",
                          "params": {"answer_id": "ans_live", "delta": "Hello "}}), flush=True)
    elif method == "session.abort":
        time.sleep(0.5)
        with open(marker, "w", encoding="utf-8") as fh:
            fh.write("aborted")
        print(json.dumps({"jsonrpc": "2.0", "id": mid, "result": {"aborting": True}}), flush=True)
        if ask_id is not None:
            print(json.dumps({"jsonrpc": "2.0", "id": ask_id,
                              "error": {"code": -32003, "message": "aborted by user"}}), flush=True)
"""


def test_gated_audio_stream_is_an_async_context_manager() -> None:
    """LiveKit 1.9.8 enters a wrapped TTS stream with `async with`; the
    barge-in wrapper must expose the context-manager protocol and close the
    inner stream on exit."""

    class FakeStream:
        def __init__(self) -> None:
            self.done = False
            self.closed = False

        def __aiter__(self):
            return self

        async def __anext__(self):
            if self.done:
                raise StopAsyncIteration
            self.done = True
            return "chunk"

        async def aclose(self) -> None:
            self.closed = True

    async def scenario() -> None:
        controller = live_barge_in.BargeInController()
        controller.begin_turn()
        inner = FakeStream()
        stream = live_barge_in.GatedAudioStream(inner, controller.generation, controller)
        async with stream as entered:
            assert entered is stream
            assert await anext(entered) == "chunk"
        assert inner.closed is True

    asyncio.run(scenario())


def test_barge_in_stops_playback_within_200ms_drops_late_chunks_and_aborts_turn(
    tmp_path: Path,
) -> None:
    marker = tmp_path / "aborted.txt"
    script = tmp_path / "fake_sidecar.py"
    script.write_text(FAKE_SIDECAR, encoding="utf-8")

    client = live_brain.SidecarBrainClient(
        command=[sys.executable, str(script), str(marker)],
        env={**os.environ, "RUOXI_WORKSPACE": str(tmp_path / "workspace")},
        cwd=REPO,
    )

    class FakeSession:
        def __init__(self, stop_event: asyncio.Event) -> None:
            self.handlers: dict[str, object] = {}
            self.interrupts: list[float] = []
            self.stop_event = stop_event

        def on(self, event: str, callback) -> "FakeSession":
            self.handlers[event] = callback
            return self

        def interrupt(self) -> None:
            self.interrupts.append(time.monotonic())
            self.stop_event.set()

    class FakeTts:
        def synthesize(self, text: str, *args, **kwargs):
            return self._stream()

        async def _stream(self):
            yield "chunk-before"
            await gate.wait()
            yield "chunk-late"

    async def scenario() -> None:
        gate = asyncio.Event()
        stop_event = asyncio.Event()
        session = FakeSession(stop_event)
        controller = live_barge_in.BargeInController(
            abort_turn=client.abort, clock=time.monotonic
        )
        live_barge_in.install_barge_in(session, controller)
        assert controller.stop_playback == session.interrupt

        # A live turn starts speaking; its first TTS chunk plays and a second
        # chunk is already queued for playback.
        tts = live_barge_in.GatedTts(FakeTts(), controller)
        stream = tts.synthesize("hello live")
        assert await anext(stream) == "chunk-before"
        generation = controller.generation
        assert controller.is_speaking is True
        assert controller.enqueue_chunk(generation, "chunk-queued") is True
        assert controller.pending_chunks == ("chunk-queued",)

        # The sidecar turn is in flight when speech starts.
        events: list[object] = []
        token_seen = asyncio.Event()

        async def run_ask() -> None:
            try:
                async for event in client.stream_ask("hello live"):
                    events.append(event)
                    if isinstance(event, live_brain.BrainToken):
                        token_seen.set()
            except live_brain.BrainBridgeError as exc:
                events.append(exc)

        ask_task = asyncio.create_task(run_ask())
        await asyncio.wait_for(token_seen.wait(), timeout=2.0)
        assert any(isinstance(e, live_brain.BrainToken) for e in events), events

        # User speech onset fires the LiveKit user-state event while the agent
        # is speaking. Playback must stop within 200 ms, without waiting for
        # the sidecar abort round-trip.
        speech_at = time.monotonic()
        handler = session.handlers["user_state_changed"]
        handler(SimpleNamespace(new_state="speaking"))  # type: ignore[operator]
        await asyncio.wait_for(stop_event.wait(), timeout=1.0)
        assert session.interrupts, "playback was never stopped"
        stop_delay_ms = (session.interrupts[0] - speech_at) * 1000.0
        assert stop_delay_ms < 200.0, stop_delay_ms
        assert controller.last_interrupt_ms is not None
        assert controller.last_interrupt_ms < 200.0

        # Queued chunks are discarded, and the stream's late chunk is dropped.
        assert controller.is_speaking is False
        assert controller.pending_chunks == ()
        assert controller.pop_chunk() is None
        gate.set()
        try:
            late = await asyncio.wait_for(anext(stream), timeout=1.0)
        except StopAsyncIteration:
            late = None
        assert late is None
        assert controller.enqueue_chunk(generation, "chunk-after") is False

        # The sidecar saw session.abort and the active ask ended aborted.
        await asyncio.wait_for(ask_task, timeout=5.0)
        assert marker.is_file(), "sidecar never received session.abort"
        assert any(
            isinstance(e, live_brain.BrainBridgeError) and "aborted" in str(e)
            for e in events
        ), events

    try:
        asyncio.run(scenario())
    finally:
        client.close()
