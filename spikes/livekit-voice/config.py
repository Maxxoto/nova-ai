"""Configuration for the LiveKit + Resemble live-voice spike.

Pure stdlib so the guardrails run in the repository gate without installing the
LiveKit or Resemble packages. Secrets are never included in errors or repr.
"""

from __future__ import annotations

import os
from dataclasses import dataclass, field
from typing import Mapping

REQUIRED = (
    "LIVEKIT_URL",
    "LIVEKIT_API_KEY",
    "LIVEKIT_API_SECRET",
    "RESEMBLE_API_KEY",
    "RESEMBLE_VOICE_UUID",
)

PRECISIONS = ("PCM_16", "PCM_24", "PCM_32", "MULAW")
OUTPUT_FORMATS = ("wav", "mp3")
DEFAULT_SAMPLE_RATE = 24_000


class ConfigError(ValueError):
    """A live-session setting is missing or invalid."""


@dataclass(frozen=True)
class LiveVoiceConfig:
    livekit_url: str
    livekit_api_key: str = field(repr=False)
    livekit_api_secret: str = field(repr=False)
    resemble_api_key: str = field(repr=False)
    resemble_voice_uuid: str
    resemble_sample_rate: int = DEFAULT_SAMPLE_RATE
    resemble_precision: str = "PCM_16"
    resemble_output_format: str = "wav"
    smoke_phrase: str = "Ruoxi live voice smoke test."

    def public_summary(self) -> dict[str, object]:
        """Fields that are safe to log while redacting credentials."""
        return {
            "livekit_url": self.livekit_url,
            "livekit_api_key": "<redacted>",
            "livekit_api_secret": "<redacted>",
            "resemble_api_key": "<redacted>",
            "resemble_voice_uuid": self.resemble_voice_uuid,
            "resemble_sample_rate": self.resemble_sample_rate,
            "resemble_precision": self.resemble_precision,
            "resemble_output_format": self.resemble_output_format,
            "smoke_phrase": self.smoke_phrase,
        }


OFFLINE_VALUES = ("1", "true", "yes", "on")


def offline_requested(env: Mapping[str, str] | None = None) -> bool:
    """Whether the environment carries the shell's offline flag."""
    source: Mapping[str, str] = os.environ if env is None else env
    return source.get("RUOXI_OFFLINE", "").strip().lower() in OFFLINE_VALUES


def load(env: Mapping[str, str] | None = None, *, offline: bool = False) -> LiveVoiceConfig:
    """Read and validate live-voice settings from `env` (or `os.environ`).

    Offline mode is refused before any credential is read or validated: both an
    explicit `offline=True` and `RUOXI_OFFLINE` in the environment block it.
    """
    source: Mapping[str, str] = os.environ if env is None else env
    if offline or offline_requested(source):
        raise ConfigError("live conversation is disabled in offline mode")

    missing = [name for name in REQUIRED if not source.get(name, "").strip()]
    if missing:
        raise ConfigError("missing required environment variable(s): " + ", ".join(missing))

    livekit_url = source["LIVEKIT_URL"].strip()
    if not livekit_url.startswith(("ws://", "wss://")):
        raise ConfigError("LIVEKIT_URL must start with ws:// or wss://")

    raw_rate = source.get("RESEMBLE_SAMPLE_RATE", str(DEFAULT_SAMPLE_RATE)).strip()
    try:
        sample_rate = int(raw_rate)
    except ValueError as exc:
        raise ConfigError("RESEMBLE_SAMPLE_RATE must be an integer") from exc
    if not 8_000 <= sample_rate <= 96_000:
        raise ConfigError("RESEMBLE_SAMPLE_RATE must be between 8000 and 96000")

    precision = source.get("RESEMBLE_PRECISION", "PCM_16").strip().upper()
    if precision not in PRECISIONS:
        raise ConfigError("RESEMBLE_PRECISION must be one of " + ", ".join(PRECISIONS))

    output_format = source.get("RESEMBLE_OUTPUT_FORMAT", "wav").strip().lower()
    if output_format not in OUTPUT_FORMATS:
        raise ConfigError("RESEMBLE_OUTPUT_FORMAT must be one of " + ", ".join(OUTPUT_FORMATS))

    return LiveVoiceConfig(
        livekit_url=livekit_url,
        livekit_api_key=source["LIVEKIT_API_KEY"].strip(),
        livekit_api_secret=source["LIVEKIT_API_SECRET"].strip(),
        resemble_api_key=source["RESEMBLE_API_KEY"].strip(),
        resemble_voice_uuid=source["RESEMBLE_VOICE_UUID"].strip(),
        resemble_sample_rate=sample_rate,
        resemble_precision=precision,
        resemble_output_format=output_format,
        smoke_phrase=source.get(
            "RUOXI_LIVE_PHRASE", "Ruoxi live voice smoke test."
        ).strip(),
    )
