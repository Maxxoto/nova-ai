"""Configuration for the LiveKit + Resemble live-voice spike.

Pure stdlib so the guardrails run in the repository gate without installing the
LiveKit or Resemble packages. Secrets are never included in errors or repr.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
from dataclasses import dataclass, field
from pathlib import Path
from typing import Callable, Mapping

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


DEFAULT_SETTINGS_FILE = (
    Path.home() / "Library" / "Application Support" / "com.ruoxi.shell" / "settings.json"
)


def _local_keychain_key() -> str | None:
    """Read the Resemble key the shell saved under its Keychain account.

    Best-effort: a locked Keychain or non-macOS host returns None and the
    caller keeps the environment value. The key is never logged.
    """
    if sys.platform != "darwin":
        return None
    try:
        result = subprocess.run(
            [
                "security",
                "find-generic-password",
                "-s",
                "com.ruoxi.shell",
                "-a",
                "resemble-api-key",
                "-w",
            ],
            capture_output=True,
            text=True,
            timeout=3,
            check=False,
        )
    except (OSError, subprocess.SubprocessError):
        return None
    if result.returncode != 0:
        return None
    value = result.stdout.strip()
    return value or None


def apply_user_settings(
    source: Mapping[str, str],
    resemble_key: str,
    voice_uuid: str,
    *,
    keychain_reader: Callable[[], str | None] | None = None,
) -> tuple[str, str]:
    """Overlay the Settings voice and Keychain key written by the shell.

    Environment values stay the developer fallback; when the profile names a
    Resemble voice it wins, and a saved Keychain entry replaces the env key.
    """
    raw_path = source.get("RUOXI_LIVE_SETTINGS_FILE", "").strip()
    path = Path(raw_path) if raw_path else DEFAULT_SETTINGS_FILE
    try:
        profile = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return resemble_key, voice_uuid
    live = profile.get("live_conversation") if isinstance(profile, dict) else None
    if not isinstance(live, dict):
        return resemble_key, voice_uuid
    if str(live.get("provider") or "resemble").strip().lower() != "resemble":
        return resemble_key, voice_uuid
    selected_voice = live.get("voice")
    if isinstance(selected_voice, str) and selected_voice.strip():
        voice_uuid = selected_voice.strip()
    if live.get("key_set") is True:
        reader = keychain_reader or _local_keychain_key
        stored = reader()
        if stored:
            resemble_key = stored.strip()
    return resemble_key, voice_uuid


def load(env: Mapping[str, str] | None = None, *, offline: bool = False) -> LiveVoiceConfig:
    """Read and validate live-voice settings from `env` (or `os.environ`).

    Offline mode is refused before any credential is read or validated: both an
    explicit `offline=True` and `RUOXI_OFFLINE` in the environment block it.
    """
    source: Mapping[str, str] = os.environ if env is None else env
    if offline or offline_requested(source):
        raise ConfigError("live conversation is disabled in offline mode")

    livekit_url = source.get("LIVEKIT_URL", "").strip()
    if not livekit_url:
        missing = [name for name in REQUIRED if not source.get(name, "").strip()]
        raise ConfigError("missing required environment variable(s): " + ", ".join(missing))

    resemble_key = source.get("RESEMBLE_API_KEY", "").strip()
    voice_uuid = source.get("RESEMBLE_VOICE_UUID", "").strip()
    # The agent process reads the shell's Settings profile; callers passing a
    # plain env map (tests and the Phase 0 loader) stay pure unless they name
    # RUOXI_LIVE_SETTINGS_FILE explicitly.
    if env is None or source.get("RUOXI_LIVE_SETTINGS_FILE", "").strip():
        resemble_key, voice_uuid = apply_user_settings(source, resemble_key, voice_uuid)

    missing: list[str] = []
    if not source.get("LIVEKIT_API_KEY", "").strip():
        missing.append("LIVEKIT_API_KEY")
    if not source.get("LIVEKIT_API_SECRET", "").strip():
        missing.append("LIVEKIT_API_SECRET")
    if not resemble_key:
        missing.append("RESEMBLE_API_KEY")
    if not voice_uuid:
        missing.append("RESEMBLE_VOICE_UUID")
    if missing:
        raise ConfigError("missing required environment variable(s): " + ", ".join(missing))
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
        resemble_api_key=resemble_key,
        resemble_voice_uuid=voice_uuid,
        resemble_sample_rate=sample_rate,
        resemble_precision=precision,
        resemble_output_format=output_format,
        smoke_phrase=source.get(
            "RUOXI_LIVE_PHRASE", "Ruoxi live voice smoke test."
        ).strip(),
    )
