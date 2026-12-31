#!/usr/bin/env python3
"""Local STT adapter for the Ruoxi live-conversation agent (RFC-0034, R3).

The live agent worker must turn endpointed microphone audio into a transcript
through Ruoxi's existing local Whisper/Parakeet path, never through a cloud
STT provider. This module is the LiveKit Agents `STT` adapter: it buffers the
PCM16 frames the room delivers, resamples them to whisper's 16 kHz mono, and
runs the local Rust bridge (`shell/src-tauri/src/bin/live_stt_bridge.rs`) which
calls the same `voice::transcribe_with_backend` path PTT and meetings use.

The bridge contract is deliberately small and local:

- bridge stdin: raw PCM16 little-endian, 16 kHz, mono
- bridge stdout: the transcript text
- bridge stderr: diagnostics, never credentials

The LiveKit package is imported lazily so the repository gate can exercise the
adapter with a stub module and without installing the agent extras. No cloud
STT provider is imported or contacted here; the bridge gets no cloud API keys
in its environment.
"""

from __future__ import annotations

import array
import asyncio
import os
import shlex
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Mapping, Sequence

TARGET_RATE = 16_000
FRAME_MS = 20

#: Cloud credentials the local STT bridge never needs. The live session hands
#: its environment to the helper, so drop them before running the bridge.
_CLOUD_CREDENTIALS = frozenset(
    {
        "LIVEKIT_API_KEY",
        "LIVEKIT_API_SECRET",
        "RESEMBLE_API_KEY",
        "RESEMBLE_VOICE_UUID",
        "OPENAI_API_KEY",
        "DEEPGRAM_API_KEY",
        "ELEVENLABS_API_KEY",
        "ASSEMBLYAI_API_KEY",
        "GOOGLE_API_KEY",
        "AZURE_SPEECH_KEY",
        "AWS_ACCESS_KEY_ID",
        "AWS_SECRET_ACCESS_KEY",
    }
)


class LocalSttError(RuntimeError):
    """The local STT adapter or its bridge could not transcribe a turn."""


def _bridge_binary() -> Path | None:
    root = Path(__file__).resolve().parents[1]
    tauri = root / "shell" / "src-tauri"
    for profile in ("release", "debug"):
        candidate = tauri / "target" / profile / "live_stt_bridge"
        if candidate.is_file():
            return candidate
    return None


def default_bridge_command() -> list[str]:
    """Resolve the local bridge command.

    `RUOXI_LIVE_STT_BRIDGE` wins (a packaged app points it at the bundled
    bridge). Otherwise use the built debug/release binary, or invoke the Rust
    crate through cargo while developing.
    """
    configured = os.environ.get("RUOXI_LIVE_STT_BRIDGE", "").strip()
    if configured:
        return shlex.split(configured)
    binary = _bridge_binary()
    if binary is not None:
        return [str(binary)]
    manifest = Path(__file__).resolve().parents[1] / "shell" / "src-tauri" / "Cargo.toml"
    if manifest.is_file():
        return [
            "cargo",
            "run",
            "--quiet",
            "--manifest-path",
            str(manifest),
            "--bin",
            "live_stt_bridge",
            "--",
        ]
    raise LocalSttError(
        "local STT bridge not found; build it or set RUOXI_LIVE_STT_BRIDGE"
    )


@dataclass
class LocalSttBridge:
    """Runs the local Rust Whisper/Parakeet bridge for one PCM16 utterance."""

    command: Sequence[str] | None = None
    env: Mapping[str, str] | None = None
    timeout: float = 60.0

    def _command(self) -> list[str]:
        if self.command:
            return list(self.command)
        return default_bridge_command()

    def transcribe(self, pcm_16k_mono: bytes) -> str:
        """Transcribe 16 kHz mono PCM16 audio through the local bridge."""
        if not pcm_16k_mono:
            return ""
        env = dict(os.environ if self.env is None else self.env)
        for name in _CLOUD_CREDENTIALS:
            env.pop(name, None)
        command = self._command()
        try:
            completed = subprocess.run(
                command,
                input=pcm_16k_mono,
                capture_output=True,
                timeout=self.timeout,
                env=env,
                check=False,
            )
        except FileNotFoundError as exc:
            raise LocalSttError(
                f"local STT bridge is not available: {command[0]}"
            ) from exc
        except subprocess.TimeoutExpired as exc:
            raise LocalSttError("local STT bridge timed out") from exc
        except OSError as exc:
            raise LocalSttError(f"local STT bridge failed to start: {exc}") from exc
        if completed.returncode != 0:
            detail = completed.stderr.decode("utf-8", "replace").strip()
            detail = detail.splitlines()[-1] if detail else "bridge exited non-zero"
            raise LocalSttError(f"local STT bridge failed: {detail}")
        return completed.stdout.decode("utf-8", "replace").strip()


def _frame_payload(frame: Any) -> tuple[bytes, int, int]:
    """The raw PCM16 bytes, sample rate and channel count of one frame."""
    data = getattr(frame, "data", frame)
    if hasattr(data, "cast"):
        try:
            data = data.cast("B")
        except (TypeError, ValueError):
            pass
    payload = bytes(data)
    sample_rate = int(getattr(frame, "sample_rate", TARGET_RATE) or TARGET_RATE)
    channels = int(getattr(frame, "channels", 1) or 1)
    return payload, sample_rate, channels


def pcm16_to_local_mono(
    payload: bytes, sample_rate: int = TARGET_RATE, channels: int = 1
) -> bytes:
    """Convert PCM16 audio at any rate/channel count to 16 kHz mono PCM16."""
    if not payload:
        return b""
    samples = array.array("h")
    samples.frombytes(payload[: len(payload) - (len(payload) % 2)])
    if sys.byteorder != "little":
        samples.byteswap()
    if channels > 1:
        mono = array.array(
            "h",
            (
                int(
                    round(
                        sum(samples[i : i + channels]) / channels
                    )
                )
                for i in range(0, len(samples) - channels + 1, channels)
            ),
        )
    else:
        mono = samples
    if not mono:
        return b""
    if sample_rate == TARGET_RATE:
        result = mono
    else:
        ratio = sample_rate / TARGET_RATE
        count = max(1, int(round(len(mono) / ratio)))
        out = array.array("h", [0]) * count
        last = len(mono) - 1
        for index in range(count):
            source = index * ratio
            low = int(source)
            if low >= last:
                out[index] = mono[last]
                continue
            high = low + 1
            fraction = source - low
            value = mono[low] * (1.0 - fraction) + mono[high] * fraction
            out[index] = max(-32768, min(32767, int(round(value))))
        result = out
    if sys.byteorder != "little":
        result.byteswap()
    return result.tobytes()


def _make_event(stt_mod: Any, text: str, language: str | None) -> Any:
    """Build a LiveKit final-transcript SpeechEvent, staying version tolerant."""
    event_type = getattr(getattr(stt_mod, "SpeechEventType", None), "FINAL_TRANSCRIPT", "final_transcript")
    data_cls = getattr(stt_mod, "SpeechData", None)
    if data_cls is None:
        alternatives = [{"language": language or "", "text": text}]
    else:
        alternatives = []
        for kwargs in (
            {"language": language or "", "text": text, "confidence": 1.0},
            {"language": language or "", "text": text},
        ):
            try:
                alternatives.append(data_cls(**kwargs))
                break
            except TypeError:
                continue
        if not alternatives:
            raise LocalSttError("could not build LiveKit SpeechData")
    event_cls = getattr(stt_mod, "SpeechEvent", None)
    if event_cls is None:
        return {"type": event_type, "alternatives": alternatives}
    return event_cls(type=event_type, alternatives=alternatives)


_SENTINEL = object()


class _LocalSttStream:
    """A LiveKit RecognizeStream-compatible utterance buffer."""

    def __init__(self, owner: "_LiveStt", language: str | None = None) -> None:
        self._owner = owner
        self._language = language
        self._frames: list[Any] = []
        self._ended = False
        self._closed = False
        self._queue: asyncio.Queue[Any] = asyncio.Queue()
        self._task: asyncio.Task[Any] | None = None

    def push_frame(self, frame: Any) -> None:
        if self._closed:
            return
        if self._ended:
            raise LocalSttError("audio frame pushed after end_input")
        self._frames.append(frame)

    def end_input(self) -> None:
        """The user ended the spoken turn: transcribe what was buffered."""
        if self._ended:
            return
        self._ended = True
        try:
            loop = asyncio.get_running_loop()
        except RuntimeError:
            return
        self._task = loop.create_task(self._finalize())

    def flush(self) -> None:
        self.end_input()

    async def _finalize(self) -> None:
        try:
            text = await self._owner._transcribe_frames(self._frames, self._language)
            await self._queue.put(_make_event(self._owner._stt_mod, text, self._language))
        except Exception as exc:  # noqa: BLE001 - raised to the caller below
            await self._queue.put(exc)
        finally:
            await self._queue.put(_SENTINEL)

    def __aiter__(self) -> "_LocalSttStream":
        return self

    async def __anext__(self) -> Any:
        if not self._ended:
            while not self._ended:
                await asyncio.sleep(0.01)
        if self._task is None and not self._closed:
            self._task = asyncio.get_running_loop().create_task(self._finalize())
        item = await self._queue.get()
        if item is _SENTINEL:
            raise StopAsyncIteration
        if isinstance(item, Exception):
            raise item
        return item

    async def aclose(self) -> None:
        self._closed = True
        if self._task is not None and not self._task.done():
            self._task.cancel()
            try:
                await self._task
            except (asyncio.CancelledError, Exception):
                pass

    async def __aenter__(self) -> "_LocalSttStream":
        return self

    async def __aexit__(self, *_exc: Any) -> None:
        await self.aclose()


class _LiveStt:
    """Mixin-style implementation; built against the livekit stt base below."""

    def __init__(self, stt_mod: Any, bridge: LocalSttBridge, language: str | None = None) -> None:
        self._stt_mod = stt_mod
        self._bridge = bridge
        self._default_language = language

    async def _transcribe_frames(self, frames: Sequence[Any], language: str | None) -> str:
        pcm = bytearray()
        for frame in frames:
            payload, rate, channels = _frame_payload(frame)
            pcm.extend(pcm16_to_local_mono(payload, rate, channels))
        return await asyncio.to_thread(self._bridge.transcribe, bytes(pcm))

    async def _recognize_impl(
        self,
        buffer: Any,
        *,
        language: str | None = None,
        conn_options: Any = None,
    ) -> Any:
        if isinstance(buffer, (list, tuple)):
            frames = list(buffer)
        else:
            frames = [buffer]
        text = await self._transcribe_frames(frames, language or self._default_language)
        return _make_event(self._stt_mod, text, language or self._default_language)

    def stream(
        self,
        *,
        language: str | None = None,
        conn_options: Any = None,
    ) -> _LocalSttStream:
        return _LocalSttStream(self, language or self._default_language)


def _load_stt_module() -> Any:
    try:
        from livekit.agents import stt  # type: ignore
    except ImportError as exc:  # pragma: no cover - depends on the host env
        raise LocalSttError(
            "live conversation needs the LiveKit Agents packages named in "
            "spikes/livekit-voice/requirements.txt (livekit-agents[resemble])"
        ) from exc
    return stt


def build_live_stt(
    *,
    bridge: LocalSttBridge | None = None,
    language: str | None = None,
    stt_mod: Any | None = None,
) -> Any:
    """Build the LiveKit `STT` adapter backed by the local Whisper/Parakeet path."""
    module = _load_stt_module() if stt_mod is None else stt_mod
    base = module.STT
    resolved_bridge = bridge or LocalSttBridge()

    class LocalLiveKitStt(base):  # type: ignore[misc, valid-type]
        def __init__(self, inner: _LiveStt) -> None:
            self._inner = inner
            capabilities = None
            caps_cls = getattr(module, "STTCapabilities", None)
            if caps_cls is not None:
                try:
                    capabilities = caps_cls(streaming=True, interim_results=False)
                except TypeError:
                    capabilities = None
            try:
                super().__init__(capabilities=capabilities)
            except TypeError:
                try:
                    super().__init__()
                except TypeError:
                    pass

        async def _recognize_impl(self, buffer: Any, *, language: str | None = None, conn_options: Any = None) -> Any:
            return await self._inner._recognize_impl(
                buffer, language=language, conn_options=conn_options
            )

        def stream(self, *, language: str | None = None, conn_options: Any = None) -> _LocalSttStream:
            return self._inner.stream(language=language, conn_options=conn_options)

    adapter = LocalLiveKitStt(_LiveStt(module, resolved_bridge, language))
    adapter._local_stt = adapter._inner  # stable handle for tests and debug logs
    return adapter


def local_stt() -> Any:
    """The agent entrypoint's one-call factory for the live STT adapter."""
    return build_live_stt()
