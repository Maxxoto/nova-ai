"""Guardrails for the LiveKit + Resemble live-voice spike configuration."""

from __future__ import annotations

import importlib.util
import sys
from pathlib import Path

import pytest

REPO = Path(__file__).resolve().parents[2]
CONFIG_PATH = REPO / "spikes" / "livekit-voice" / "config.py"
SPEC = importlib.util.spec_from_file_location("live_voice_config", CONFIG_PATH)
assert SPEC is not None and SPEC.loader is not None
live_voice_config = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = live_voice_config
SPEC.loader.exec_module(live_voice_config)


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


def test_live_voice_config_loads_required_values() -> None:
    config = live_voice_config.load(env())
    assert config.livekit_url == "wss://ruoxi-test.livekit.cloud"
    assert config.resemble_voice_uuid == "voice-123"
    assert config.resemble_sample_rate == 24_000
    assert config.resemble_precision == "PCM_16"
    assert config.resemble_output_format == "wav"


def test_live_voice_config_refuses_offline_mode() -> None:
    with pytest.raises(live_voice_config.ConfigError, match="offline"):
        live_voice_config.load(env(), offline=True)
    # The shell passes RUOXI_OFFLINE; a caller that forgets the explicit flag
    # still refuses before reading or validating any credential.
    for value in ("1", "true", "yes", "on"):
        with pytest.raises(live_voice_config.ConfigError, match="offline"):
            live_voice_config.load(env(RUOXI_OFFLINE=value))
    with pytest.raises(live_voice_config.ConfigError, match="offline"):
        live_voice_config.load({"RUOXI_OFFLINE": "true"})


def test_live_voice_config_names_missing_variable() -> None:
    incomplete = env()
    del incomplete["RESEMBLE_API_KEY"]
    with pytest.raises(live_voice_config.ConfigError, match="RESEMBLE_API_KEY"):
        live_voice_config.load(incomplete)


def test_live_voice_config_rejects_non_websocket_livekit_url() -> None:
    with pytest.raises(live_voice_config.ConfigError, match="ws://"):
        live_voice_config.load(env(LIVEKIT_URL="https://ruoxi-test.livekit.cloud"))


def test_live_voice_config_rejects_unknown_precision_and_format() -> None:
    with pytest.raises(live_voice_config.ConfigError, match="RESEMBLE_PRECISION"):
        live_voice_config.load(env(RESEMBLE_PRECISION="MP3_ISH"))
    with pytest.raises(live_voice_config.ConfigError, match="RESEMBLE_OUTPUT_FORMAT"):
        live_voice_config.load(env(RESEMBLE_OUTPUT_FORMAT="ogg"))


def test_live_voice_config_redacts_secrets() -> None:
    config = live_voice_config.load(env())
    summary = config.public_summary()
    assert summary["livekit_api_key"] == "<redacted>"
    assert summary["livekit_api_secret"] == "<redacted>"
    assert summary["resemble_api_key"] == "<redacted>"
    rendered = repr(config) + str(summary)
    for secret in ("lk-key", "lk-secret", "resemble-secret"):
        assert secret not in rendered
