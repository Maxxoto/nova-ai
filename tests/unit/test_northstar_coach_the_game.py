"""The coach-the-game northstar reports a failed leg's own output.

The metric must fail closed and make a compile or test error readable on
stderr instead of naming a leg with an empty output block.
"""

from __future__ import annotations

import os
import subprocess
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
SCRIPT = REPO / "scripts" / "northstar" / "coach-the-game.sh"

RUST_TESTS = (
    "watcher::tests::watcher_respects_its_frame_budget",
    "watcher::tests::watcher_idles_when_the_window_loses_focus",
    "ask::tests::ask_uses_the_buffered_frames",
    "settings::tests::hud_mode_round_trips_through_settings",
    "watcher::tests::guide_link_opens_only_http_urls",
    "watcher::tests::stopping_the_watch_drops_the_buffer",
)


def make_root(tmp_path: Path) -> tuple[Path, Path]:
    (tmp_path / "shell" / "src-tauri").mkdir(parents=True)
    subprocess.run(["git", "init", "-q"], cwd=tmp_path, check=True)
    bin_dir = tmp_path / "bin"
    bin_dir.mkdir()
    cargo = bin_dir / "cargo"
    cargo.write_text(
        "#!/usr/bin/env bash\n"
        'if [[ " $* " == *" --list "* ]]; then\n'
        + "".join(f"  printf '%s\\n' '{name}: test'\n" for name in RUST_TESTS)
        + "  exit 0\n"
        "fi\n"
        "printf 'error[E0425]: cannot find value `boom` in this scope\\n' >&2\n"
        "exit 101\n"
    )
    cargo.chmod(0o755)
    uv = bin_dir / "uv"
    uv.write_text(
        "#!/usr/bin/env bash\n"
        "printf '1 failed\\n'\n"
        "exit 1\n"
    )
    uv.chmod(0o755)
    return tmp_path, bin_dir


def test_a_failed_rust_leg_prints_cargo_stderr(tmp_path):
    root, bin_dir = make_root(tmp_path)
    env = dict(os.environ)
    env["PATH"] = f"{bin_dir}:{env['PATH']}"

    result = subprocess.run(
        ["bash", str(SCRIPT)],
        cwd=root,
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )

    assert result.returncode != 0
    assert result.stdout.strip() == "0"
    assert "error[E0425]: cannot find value `boom` in this scope" in result.stderr
