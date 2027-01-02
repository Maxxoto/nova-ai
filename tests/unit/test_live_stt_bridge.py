"""R3 of `docs/prd/live-conversation.md`: the live agent transcribes an
endpointed turn through the existing local Whisper/Parakeet bridge via a
LiveKit STT adapter, and never sends microphone audio to a cloud STT provider.

No LiveKit install, no model file and no network: a stub `livekit.agents.stt`
module stands in for the SDK at the STT base/event boundary, and a throwaway
local bridge executable records the exact PCM it received. The adapter and the
resampling are the shipping code.
"""

from __future__ import annotations

import array
import asyncio
import importlib.util
import sys
import types
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
STT_PATH = REPO / "scripts" / "live_stt.py"
SPEC = importlib.util.spec_from_file_location("ruoxi_live_stt", STT_PATH)
assert SPEC is not None and SPEC.loader is not None
live_stt = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = live_stt
SPEC.loader.exec_module(live_stt)


class FakeSpeechData:
    def __init__(self, *, language: str, text: str, confidence: float = 0.0, **_ignored) -> None:
        self.language = language
        self.text = text
        self.confidence = confidence


class FakeSpeechEvent:
    def __init__(self, *, type: str, alternatives: list) -> None:
        self.type = type
        self.alternatives = alternatives


class FakeCapabilities:
    def __init__(
        self,
        *,
        streaming: bool = False,
        interim_results: bool = False,
        manual_flush: bool = False,
    ) -> None:
        self.streaming = streaming
        self.interim_results = interim_results
        self.manual_flush = manual_flush


class FakeSTT:
    def __init__(self, *, capabilities=None) -> None:
        self.capabilities = capabilities


class FakeFrame:
    def __init__(self, data: bytes, sample_rate: int = 48_000, channels: int = 1) -> None:
        self.data = bytearray(data)
        self.sample_rate = sample_rate
        self.channels = channels


def _fake_stt_module() -> types.ModuleType:
    module = types.ModuleType("livekit.agents.stt")
    module.STT = FakeSTT
    module.STTCapabilities = FakeCapabilities
    module.SpeechEvent = FakeSpeechEvent
    module.SpeechData = FakeSpeechData
    module.SpeechEventType = types.SimpleNamespace(FINAL_TRANSCRIPT="final_transcript")
    return module


def test_livekit_stt_adapter_transcribes_an_endpointed_turn_locally(tmp_path: Path) -> None:
    """A 48 kHz LiveKit turn buffer reaches the local bridge as 16 kHz mono
    PCM16, produces a final LiveKit transcript, and never touches a network or
    a cloud STT credential."""
    stt_mod = _fake_stt_module()
    livekit = types.ModuleType("livekit")
    agents = types.ModuleType("livekit.agents")
    agents.stt = stt_mod
    livekit.agents = agents
    saved = {name: sys.modules.get(name) for name in ("livekit", "livekit.agents", "livekit.agents.stt")}
    sys.modules["livekit"] = livekit
    sys.modules["livekit.agents"] = agents
    sys.modules["livekit.agents.stt"] = stt_mod

    capture = tmp_path / "captured.pcm"
    env_dump = tmp_path / "bridge-env.txt"
    bridge_script = tmp_path / "bridge.py"
    bridge_script.write_text(
        "import os, sys\n"
        "data = sys.stdin.buffer.read()\n"
        f"open({str(capture)!r}, 'wb').write(data)\n"
        "open(" + repr(str(env_dump)) + ", 'w').write("
        "'\\n'.join(sorted(os.environ)))\n"
        "print('local whisper transcript')\n"
    )
    # Cloud STT keys being present in the live agent's environment must not
    # reach the local bridge subprocess.
    started = {
        "LIVEKIT_API_KEY": "lk-key",
        "RESEMBLE_API_KEY": "resemble-key",
        "DEEPGRAM_API_KEY": "deepgram-key",
        "ANTHROPIC_API_KEY": "anthropic-key",
        "OPENAI_BASE_URL": "https://example.invalid",
        "HF_TOKEN": "hf-token",
        "GOOGLE_APPLICATION_CREDENTIALS": "/tmp/creds.json",
    }
    import os

    saved_env = {name: os.environ.get(name) for name in started}
    os.environ.update(started)
    try:
        adapter = live_stt.build_live_stt(
            bridge=live_stt.LocalSttBridge(command=[sys.executable, str(bridge_script)]),
            stt_mod=stt_mod,
        )
        assert isinstance(adapter, FakeSTT)
        assert adapter.capabilities.streaming is True
        assert adapter.capabilities.interim_results is False
        assert adapter.capabilities.manual_flush is True

        # 60 ms of 48 kHz mono PCM16 in three 20 ms LiveKit frames = 2880
        # samples in, 960 samples (1920 bytes) at whisper's 16 kHz out.
        frame_samples = 960
        raw = array.array("h", [1000] * frame_samples)
        if sys.byteorder != "little":
            raw.byteswap()
        frames = [FakeFrame(raw.tobytes()) for _ in range(3)]

        # Prove no network path exists while the turn is transcribed.
        import socket

        original_connect = socket.socket.connect
        original_create = socket.create_connection

        def no_network(*_args, **_kwargs):
            raise AssertionError("live STT must not open a network connection")

        socket.socket.connect = no_network
        socket.create_connection = no_network
        try:
            async def run_turn():
                stream = adapter.stream(language="en")
                assert stream.manual_flush is True
                for frame in frames:
                    stream.push_frame(frame)
                stream.flush()
                first = await anext(stream)
                # The same stream serves the next spoken turn: another flush
                # produces the second final transcript without ending the stream.
                for frame in frames:
                    stream.push_frame(frame)
                stream.flush()
                second = await anext(stream)
                stream.end_input()
                rest = [event async for event in stream]
                return [first, second], rest

            events, rest = asyncio.run(run_turn())
        finally:
            socket.socket.connect = original_connect
            socket.create_connection = original_create

        assert len(events) == 2
        assert rest == []
        assert events[0].type == "final_transcript"
        assert events[0].alternatives[0].text == "local whisper transcript"
        assert events[0].alternatives[0].language == "en"
        assert events[1].type == "final_transcript"
        captured = capture.read_bytes()
        assert len(captured) == 1920, "48 kHz audio is resampled to 16 kHz mono"
        assert array.array("h", captured)[0] == 1000
        bridge_env = env_dump.read_text().split("\n")
        for credential in (
            "LIVEKIT_API_KEY",
            "RESEMBLE_API_KEY",
            "DEEPGRAM_API_KEY",
            "ANTHROPIC_API_KEY",
            "OPENAI_BASE_URL",
            "HF_TOKEN",
            "GOOGLE_APPLICATION_CREDENTIALS",
        ):
            assert credential not in bridge_env
        assert "PATH" in bridge_env
        assert "HOME" in bridge_env
        source = STT_PATH.read_text()
        for provider in ("deepgram", "assemblyai", "elevenlabs", "openai", "azure", "google"):
            assert f"import {provider}" not in source
            assert f"from {provider}" not in source
    finally:
        for name, module in saved.items():
            if module is None:
                sys.modules.pop(name, None)
            else:
                sys.modules[name] = module
        for name, value in saved_env.items():
            if value is None:
                os.environ.pop(name, None)
            else:
                os.environ[name] = value

def test_closing_an_unended_stream_wakes_the_reader() -> None:
    """Tearing down an utterance without end_input must wake a waiting
    __anext__ with StopAsyncIteration instead of blocking forever."""
    adapter = live_stt.build_live_stt(
        bridge=live_stt.LocalSttBridge(command=[sys.executable, "-c", "print('unused')"]),
        stt_mod=_fake_stt_module(),
    )

    async def run() -> str:
        stream = adapter.stream(language="en")
        reader = asyncio.create_task(stream.__anext__())
        await asyncio.sleep(0)
        await stream.aclose()
        try:
            await asyncio.wait_for(reader, timeout=1.0)
        except StopAsyncIteration:
            return "stopped"
        return "value"

    assert asyncio.run(run()) == "stopped"
