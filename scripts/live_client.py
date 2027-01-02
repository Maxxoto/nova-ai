#!/usr/bin/env python3
"""LiveKit room client for Ruoxi live conversation (RFC-0034 §4.4, R2).

The Tauri shell spawns this helper for an explicit live session. It joins the
configured LiveKit room, publishes microphone audio read from stdin and writes
the agent's audio track to stdout.

Transport contract with the shell:

- stdin: raw PCM16 little-endian, 48 kHz, mono microphone frames
- stdout: raw PCM16 little-endian, 48 kHz, mono agent audio frames
- stderr: `LIVE_STATE <json>` lines (`{"state": "live"}` / `{"state": "error",
  "error": "..."}`) and throttled `LIVE_LEVEL <json>` lines
  (`{"mic": 0.0..1.0}`), never credentials

The LiveKit Python packages named in ``spikes/livekit-voice/requirements.txt``
(``livekit-agents[resemble]`` brings ``livekit.rtc``) provide the room, track
and audio-frame types. They are imported lazily so the repository gate runs
without them installed, and a missing install is reported in words rather than
a traceback.
"""

from __future__ import annotations

import array
import asyncio
import base64
import hashlib
import hmac
import json
import math
import os
import sys
import time
from dataclasses import dataclass
from pathlib import Path
from typing import Any, BinaryIO, Mapping

_SCRIPT_DIR = Path(__file__).resolve().parent
if str(_SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(_SCRIPT_DIR))
from live_events import parse_agent_packet  # noqa: E402

SAMPLE_RATE = 48_000
FRAME_MS = 20
FRAME_SAMPLES = SAMPLE_RATE * FRAME_MS // 1000
FRAME_BYTES = FRAME_SAMPLES * 2  # mono PCM16
LEVEL_INTERVAL = 0.08  # seconds between mic-level events (~12.5 Hz)
LEVEL_FULL_SCALE = 0.2  # RMS fraction of full scale mapped to level 1.0

REQUIRED = (
    "LIVEKIT_URL",
    "LIVEKIT_API_KEY",
    "LIVEKIT_API_SECRET",
    "RESEMBLE_API_KEY",
    "RESEMBLE_VOICE_UUID",
)

DEFAULT_ROOM = "ruoxi-live"
DEFAULT_IDENTITY = "ruoxi-desktop"
TOKEN_TTL_SECS = 600


class LiveClientError(RuntimeError):
    """A live-session setting or connection is missing or invalid."""


@dataclass(frozen=True)
class LiveClientConfig:
    livekit_url: str
    api_key: str
    api_secret: str
    room: str = DEFAULT_ROOM
    identity: str = DEFAULT_IDENTITY
    sample_rate: int = SAMPLE_RATE


OFFLINE_VALUES = {"1", "true", "yes", "on"}


def offline_requested(env: Mapping[str, str] | None = None) -> bool:
    """Whether the environment carries the shell's offline flag."""
    source: Mapping[str, str] = os.environ if env is None else env
    return source.get("RUOXI_OFFLINE", "").strip().lower() in OFFLINE_VALUES


def load_config(env: Mapping[str, str] | None = None, *, offline: bool = False) -> LiveClientConfig:
    """Validate the live-session environment, refusing offline mode first."""
    source: Mapping[str, str] = os.environ if env is None else env
    if offline or offline_requested(source):
        raise LiveClientError("live conversation is disabled in offline mode")
    missing = [name for name in REQUIRED if not source.get(name, "").strip()]
    if missing:
        raise LiveClientError("missing required environment variable(s): " + ", ".join(missing))
    livekit_url = source["LIVEKIT_URL"].strip()
    if not livekit_url.startswith(("ws://", "wss://")):
        raise LiveClientError("LIVEKIT_URL must start with ws:// or wss://")
    return LiveClientConfig(
        livekit_url=livekit_url,
        api_key=source["LIVEKIT_API_KEY"].strip(),
        api_secret=source["LIVEKIT_API_SECRET"].strip(),
        room=(source.get("LIVEKIT_ROOM") or DEFAULT_ROOM).strip() or DEFAULT_ROOM,
        identity=(source.get("LIVEKIT_IDENTITY") or DEFAULT_IDENTITY).strip() or DEFAULT_IDENTITY,
    )


def _b64url(raw: bytes) -> str:
    return base64.urlsafe_b64encode(raw).rstrip(b"=").decode("ascii")


def mint_token(config: LiveClientConfig, *, now: int | None = None, ttl: int = TOKEN_TTL_SECS) -> str:
    """Mint an HS256 LiveKit access token with stdlib only (no JWT package)."""
    issued = int(time.time() if now is None else now)
    header = {"alg": "HS256", "typ": "JWT"}
    claims = {
        "iss": config.api_key,
        "sub": config.identity,
        "name": config.identity,
        "nbf": issued,
        "exp": issued + ttl,
        "video": {
            "roomJoin": True,
            "room": config.room,
            "canPublish": True,
            "canSubscribe": True,
        },
    }
    signing_input = (
        _b64url(json.dumps(header, separators=(",", ":")).encode("utf-8"))
        + "."
        + _b64url(json.dumps(claims, separators=(",", ":")).encode("utf-8"))
    )
    signature = hmac.new(
        config.api_secret.encode("utf-8"),
        signing_input.encode("ascii"),
        hashlib.sha256,
    ).digest()
    return signing_input + "." + _b64url(signature)


def frame_payload(frame: Any) -> bytes:
    """The raw PCM16 bytes of a LiveKit audio frame, whatever buffer it carries."""
    data = frame.data
    if hasattr(data, "cast"):
        try:
            data = data.cast("B")
        except (TypeError, ValueError):
            pass
    return bytes(data)


def write_sample(frame: Any, chunk: bytes) -> None:
    """Copy one PCM16 chunk into a LiveKit AudioFrame's buffer."""
    data = frame.data
    view = data.cast("B") if hasattr(data, "cast") else data
    view[: len(chunk)] = chunk


def _emit(stderr: BinaryIO, state: str, **extra: Any) -> None:
    payload = {"state": state, **extra}
    line = "LIVE_STATE " + json.dumps(payload, separators=(",", ":")) + "\n"
    stderr.write(line.encode("utf-8"))
    stderr.flush()


def audio_level(chunk: bytes) -> float:
    """Perceptual 0..1 RMS level of one PCM16 mono chunk for the mic waveform."""
    usable = chunk[: len(chunk) - (len(chunk) % 2)]
    if not usable:
        return 0.0
    samples = array.array("h")
    samples.frombytes(usable)
    if sys.byteorder != "little":
        samples.byteswap()
    if not samples:
        return 0.0
    mean_square = sum(float(sample) * sample for sample in samples) / len(samples)
    rms = math.sqrt(mean_square) / 32768.0
    return max(0.0, min(1.0, math.sqrt(rms / LEVEL_FULL_SCALE)))


def _emit_level(stderr: BinaryIO, mic: float) -> None:
    payload = {"mic": round(max(0.0, min(1.0, mic)), 3)}
    line = "LIVE_LEVEL " + json.dumps(payload, separators=(",", ":")) + "\n"
    stderr.write(line.encode("utf-8"))
    stderr.flush()


def _emit_event(stderr: BinaryIO, prefix: str, payload: Mapping[str, Any]) -> None:
    line = prefix + " " + json.dumps(dict(payload), separators=(",", ":")) + "\n"
    stderr.write(line.encode("utf-8"))
    stderr.flush()


def _load_rtc():
    try:
        from livekit import rtc  # type: ignore
    except ImportError as exc:  # pragma: no cover - depends on the host env
        raise LiveClientError(
            "live voice needs the LiveKit Python packages named in "
            "spikes/livekit-voice/requirements.txt (livekit-agents[resemble])"
        ) from exc
    return rtc


async def run(
    config: LiveClientConfig,
    *,
    stdin: BinaryIO | None = None,
    stdout: BinaryIO | None = None,
    stderr: BinaryIO | None = None,
    rtc: Any | None = None,
    connect_timeout: float = 15.0,
) -> int:
    """Join the room, publish microphone audio and play the agent track.

    Returns 0 on a clean stop and 1 after reporting an error on stderr. The
    session runs until stdin closes or the room disconnects.
    """
    stdin = sys.stdin.buffer if stdin is None else stdin
    stdout = sys.stdout.buffer if stdout is None else stdout
    stderr = sys.stderr.buffer if stderr is None else stderr
    module = _load_rtc() if rtc is None else rtc

    token = mint_token(config)
    room = module.Room()
    source = module.AudioSource(sample_rate=config.sample_rate, num_channels=1)
    local_track = module.LocalAudioTrack.create_audio_track("microphone", source)
    tasks: list[asyncio.Task[Any]] = []

    async def play_agent_track(track: Any) -> None:
        stream = module.AudioStream(track, sample_rate=config.sample_rate, num_channels=1)
        async for event in stream:
            stdout.write(frame_payload(event.frame))
            stdout.flush()

    def on_track_subscribed(track: Any, publication: Any, participant: Any) -> None:
        if getattr(track, "kind", None) == module.TrackKind.KIND_AUDIO:
            tasks.append(asyncio.create_task(play_agent_track(track)))

    def on_data_received(packet: Any) -> None:
        topic = getattr(packet, "topic", "")
        parsed = parse_agent_packet(getattr(packet, "data", None), topic=topic)
        if parsed is not None:
            _emit_event(stderr, parsed[0], parsed[1])

    # Subscribe before joining: the agent's track can already be published
    # when the room joins, and a handler installed afterwards would miss it.
    room.on("track_subscribed", on_track_subscribed)
    room.on("data_received", on_data_received)
    _emit(stderr, "connecting")
    try:
        await asyncio.wait_for(room.connect(config.livekit_url, token), connect_timeout)
        publish = room.local_participant.publish_track(
            local_track,
            module.TrackPublishOptions(source=module.TrackSource.SOURCE_MICROPHONE),
        )
        if asyncio.iscoroutine(publish):
            await publish
        _emit(stderr, "live")
    except Exception as exc:  # noqa: BLE001 - reported to the shell in words
        _emit(stderr, "error", error=f"live room connection failed: {exc}")
        try:
            disconnect = room.disconnect()
            if asyncio.iscoroutine(disconnect):
                await disconnect
        except Exception:  # noqa: BLE001
            pass
        return 1

    last_level_at = float("-inf")

    async def pump_microphone() -> None:
        nonlocal last_level_at
        while True:
            chunk = await asyncio.to_thread(stdin.read, FRAME_BYTES)
            if not chunk:
                return
            if len(chunk) % 2:
                chunk = chunk[:-1]
            if not chunk:
                continue
            frame = module.AudioFrame.create(config.sample_rate, 1, len(chunk) // 2)
            write_sample(frame, chunk)
            await source.capture_frame(frame)
            now = time.monotonic()
            if now - last_level_at >= LEVEL_INTERVAL:
                last_level_at = now
                _emit_level(stderr, audio_level(chunk))

    try:
        await pump_microphone()
    except Exception as exc:  # noqa: BLE001
        _emit(stderr, "error", error=f"microphone stream stopped: {exc}")
        return 1
    finally:
        for task in tasks:
            task.cancel()
        if tasks:
            await asyncio.gather(*tasks, return_exceptions=True)
        try:
            disconnect = room.disconnect()
            if asyncio.iscoroutine(disconnect):
                await disconnect
        except Exception:  # noqa: BLE001
            pass
    _emit(stderr, "stopped")
    return 0


def main(argv: list[str] | None = None) -> int:  # pragma: no cover - process entry
    del argv
    try:
        config = load_config(os.environ)
        return asyncio.run(run(config))
    except LiveClientError as exc:
        _emit(sys.stderr.buffer, "error", error=str(exc))
        return 1


if __name__ == "__main__":  # pragma: no cover
    raise SystemExit(main())
