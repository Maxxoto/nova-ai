"""The live agent reads the shell Settings voice and Keychain key per job."""

from __future__ import annotations

import importlib.util
import json
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
CONFIG_PATH = REPO / "spikes" / "livekit-voice" / "config.py"
SPEC = importlib.util.spec_from_file_location("live_voice_config_settings", CONFIG_PATH)
assert SPEC is not None and SPEC.loader is not None
config_mod = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = config_mod
SPEC.loader.exec_module(config_mod)


def base_env() -> dict[str, str]:
    return {
        "LIVEKIT_URL": "ws://127.0.0.1:7880",
        "LIVEKIT_API_KEY": "lk-key",
        "LIVEKIT_API_SECRET": "lk-secret",
        "RESEMBLE_API_KEY": "env-key",
        "RESEMBLE_VOICE_UUID": "79e2f1dc",
    }


def test_settings_voice_and_keychain_override_the_dev_env(tmp_path: Path) -> None:
    profile = tmp_path / "settings.json"
    profile.write_text(
        json.dumps(
            {
                "live_conversation": {
                    "provider": "resemble",
                    "voice": "91b49260",
                    "key_set": True,
                }
            }
        ),
        encoding="utf-8",
    )
    env = base_env()
    env["RUOXI_LIVE_SETTINGS_FILE"] = str(profile)
    config = config_mod.load(env)
    assert config.resemble_voice_uuid == "91b49260"
    assert config.resemble_api_key == "env-key"
    assert "env-key" not in str(config.public_summary())

    key, voice = config_mod.apply_user_settings(
        env,
        "env-key",
        "79e2f1dc",
        keychain_reader=lambda: "  keychain-key  ",
    )
    assert key == "keychain-key"
    assert voice == "91b49260"
    assert "keychain-key" not in str(config_mod.load({**env, "RESEMBLE_API_KEY": key, "RESEMBLE_VOICE_UUID": voice}).public_summary())


def test_missing_profile_keeps_env_fallback(tmp_path: Path) -> None:
    env = base_env()
    env["RUOXI_LIVE_SETTINGS_FILE"] = str(tmp_path / "missing.json")
    config = config_mod.load(env)
    assert config.resemble_voice_uuid == "79e2f1dc"
    assert config.resemble_api_key == "env-key"
    assert config_mod.apply_user_settings(env, "env-key", "79e2f1dc") == ("env-key", "79e2f1dc")
