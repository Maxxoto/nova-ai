"""R2 of `docs/prd/live-conversation.md`: the live client joins the room,
publishes microphone PCM from stdin and plays the agent track to stdout.

No network and no LiveKit install: a fake `livekit.rtc` module stands in for
the SDK at the room/track boundary and checks the calls the shipping client
makes. The token minting and PCM framing are real stdlib code.
"""

from __future__ import annotations

import asyncio
import base64
import importlib.util
import io
import json
import sys
from pathlib import Path
from types import SimpleNamespace

REPO = Path(__file__).resolve().parents[2]
CLIENT_PATH = REPO / "scripts" / "live_client.py"
SPEC = importlib.util.spec_from_file_location("ruoxi_live_client", CLIENT_PATH)
assert SPEC is not None and SPEC.loader is not None
live_client = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = live_client
SPEC.loader.exec_module(live_client)

FRAME_BYTES = live_client.FRAME_BYTES


def env(**overrides: str) -> dict[str, str]:
    base = {
        "LIVEKIT_URL": "wss://ruoxi-test.livekit.cloud",
        "LIVEKIT_API_KEY": "lk-key",
        "LIVEKIT_API_SECRET": "lk-secret",
        "RESEMBLE_API_KEY": "resemble-secret",
        "RESEMBLE_VOICE_UUID": "voice-123",
    }
    base.update(overrides)
    return base


def _decode_segment(segment: str) -> dict:
    padded = segment + "=" * (-len(segment) % 4)
    return json.loads(base64.urlsafe_b64decode(padded))


def test_token_carries_the_room_and_join_grant() -> None:
    config = live_client.load_config(env(LIVEKIT_ROOM="ruoxi-room"), offline=False)
    token = live_client.mint_token(config, now=1_700_000_000)
    header_b64, claims_b64, signature = token.split(".")
    assert _decode_segment(header_b64) == {"alg": "HS256", "typ": "JWT"}
    claims = _decode_segment(claims_b64)
    assert claims["iss"] == "lk-key"
    assert claims["sub"] == "ruoxi-desktop"
    assert claims["nbf"] == 1_700_000_000
    assert claims["exp"] == 1_700_000_600
    assert claims["video"]["room"] == "ruoxi-room"
    assert claims["video"]["roomJoin"] is True
    assert claims["video"]["canPublish"] is True
    assert claims["video"]["canSubscribe"] is True
    assert signature and "lk-secret" not in token
    with __import__("pytest").raises(live_client.LiveClientError, match="offline"):
        live_client.load_config(env(), offline=True)
    with __import__("pytest").raises(live_client.LiveClientError, match="offline"):
        live_client.load_config(env(RUOXI_OFFLINE="true"))
    with __import__("pytest").raises(live_client.LiveClientError, match="LIVEKIT_URL"):
        live_client.load_config(env(LIVEKIT_URL="https://not-websocket"), offline=False)


class FakeFrame:
    def __init__(self, data: bytes = b"") -> None:
        self.data = bytearray(data)

    @staticmethod
    def create(sample_rate: int, channels: int, samples: int) -> "FakeFrame":
        return FakeFrame(b"\x00" * (samples * channels * 2))


class FakeAudioSource:
    def __init__(self, sample_rate: int, num_channels: int) -> None:
        self.sample_rate = sample_rate
        self.num_channels = num_channels
        self.frames: list[bytes] = []

    async def capture_frame(self, frame: FakeFrame) -> None:
        self.frames.append(bytes(frame.data))


class FakeRemoteStream:
    def __init__(self, frames: list[bytes]) -> None:
        self._frames = frames
        self._index = 0

    def __aiter__(self) -> "FakeRemoteStream":
        return self

    async def __anext__(self):
        if self._index >= len(self._frames):
            raise StopAsyncIteration
        frame = FakeFrame(self._frames[self._index])
        self._index += 1
        return SimpleNamespace(frame=frame)


class FakeRoom:
    instances: list["FakeRoom"] = []

    def __init__(self) -> None:
        self.handlers: dict[str, list] = {}
        self.connected: tuple[str, str] | None = None
        self.published = []
        self.disconnected = False
        self.local_participant = SimpleNamespace(
            publish_track=lambda track, options: self.published.append((track, options))
        )
        FakeRoom.instances.append(self)

    def on(self, event: str, callback) -> "FakeRoom":
        self.handlers.setdefault(event, []).append(callback)
        return self

    async def connect(self, url: str, token: str) -> None:
        self.connected = (url, token)
        # The agent's audio track is already published when the client joins.
        track = SimpleNamespace(kind="audio", frames=[b"\x02\x00" * (FRAME_BYTES // 2)])
        for cb in self.handlers.get("track_subscribed", []):
            cb(track, object(), object())
        # The agent also publishes the turn/phase transcript packets.
        for payload in (
            {"type": "phase", "phase": "thinking"},
            {"type": "turn", "role": "user", "text": "Hello there", "at": 1700},
            {
                "type": "turn",
                "role": "assistant",
                "text": "Hi [cap_1]",
                "at": 1701,
                "citations": ["cap_1"],
            },
        ):
            packet = SimpleNamespace(topic="ruoxi.live", data=json.dumps(payload).encode())
            for cb in self.handlers.get("data_received", []):
                cb(packet)
        # A foreign topic is ignored instead of reaching the stderr protocol.
        packet = SimpleNamespace(topic="other", data=b'{"type":"phase","phase":"speaking"}')
        for cb in self.handlers.get("data_received", []):
            cb(packet)

    async def disconnect(self) -> None:
        self.disconnected = True


def fake_rtc_module():
    FakeRoom.instances = []
    return SimpleNamespace(
        Room=FakeRoom,
        AudioSource=FakeAudioSource,
        LocalAudioTrack=SimpleNamespace(
            create_audio_track=lambda name, source: SimpleNamespace(name=name, source=source)
        ),
        TrackPublishOptions=lambda source: SimpleNamespace(source=source),
        TrackSource=SimpleNamespace(SOURCE_MICROPHONE="microphone"),
        TrackKind=SimpleNamespace(KIND_AUDIO="audio", KIND_VIDEO="video"),
        AudioFrame=FakeFrame,
        AudioStream=lambda track, sample_rate, num_channels: FakeRemoteStream(track.frames),
    )


def test_audio_level_maps_silence_and_speech() -> None:
    assert live_client.audio_level(b"\x00\x00" * 960) == 0.0
    assert live_client.audio_level(b"") == 0.0
    loud = (20000).to_bytes(2, "little", signed=True) * 960
    assert live_client.audio_level(loud) > 0.9
    quiet = (500).to_bytes(2, "little", signed=True) * 960
    assert 0.0 < live_client.audio_level(quiet) < live_client.audio_level(loud)


def test_run_joins_publishes_microphone_and_plays_agent_audio() -> None:
    config = live_client.load_config(env(), offline=False)
    mic = (b"\x10\x00\x20\x00" * (FRAME_BYTES // 4)) + b"\x30\x00"
    stdin = io.BytesIO(mic[:FRAME_BYTES])
    stdout = io.BytesIO()
    stderr = io.BytesIO()
    rtc = fake_rtc_module()

    code = asyncio.run(
        live_client.run(config, stdin=stdin, stdout=stdout, stderr=stderr, rtc=rtc)
    )

    assert code == 0
    room = FakeRoom.instances[0]
    assert room.connected is not None
    assert room.connected[0] == "wss://ruoxi-test.livekit.cloud"
    assert room.published and room.published[0][0].name == "microphone"
    assert room.published[0][1].source == "microphone"
    source = room.published[0][0].source
    assert source.frames == [mic[:FRAME_BYTES]]
    assert stdout.getvalue() == b"\x02\x00" * (FRAME_BYTES // 2)
    output = stderr.getvalue().decode()
    lines = [line for line in output.splitlines() if line.startswith("LIVE_STATE ")]
    states = [json.loads(line[len("LIVE_STATE "):])["state"] for line in lines]
    assert states == ["connecting", "live", "stopped"]
    levels = [
        json.loads(line[len("LIVE_LEVEL "):])["mic"]
        for line in output.splitlines()
        if line.startswith("LIVE_LEVEL ")
    ]
    assert len(levels) == 1
    assert 0.0 < levels[0] <= 1.0
    phases = [
        json.loads(line[len("LIVE_PHASE "):])["phase"]
        for line in output.splitlines()
        if line.startswith("LIVE_PHASE ")
    ]
    assert phases == ["thinking"]
    turns = [
        json.loads(line[len("LIVE_TURN "):])
        for line in output.splitlines()
        if line.startswith("LIVE_TURN ")
    ]
    assert [turn["role"] for turn in turns] == ["user", "assistant"]
    assert turns[0]["text"] == "Hello there"
    assert turns[1]["citations"] == ["cap_1"]
    assert "lk-secret" not in output
    assert "resemble-secret" not in output
    assert room.disconnected is True
