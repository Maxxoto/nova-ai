"""The show-the-panel-refusal northstar fails closed on setup errors.

An unavailable pnpm or Playwright install is an infrastructure failure: the
script must exit 2, echo 0 on stdout so a naive reader cannot mistake it for a
target hit, and name the failing setup step on stderr.
"""

from __future__ import annotations

import os
import shutil
import subprocess
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
SCRIPT = REPO / "scripts" / "northstar" / "show-the-panel-refusal.sh"


def make_root(tmp_path: Path) -> tuple[Path, Path]:
    (tmp_path / "shell" / "ui").mkdir(parents=True)
    subprocess.run(["git", "init", "-q"], cwd=tmp_path, check=True)
    bin_dir = tmp_path / "bin"
    bin_dir.mkdir()
    git = shutil.which("git")
    assert git is not None
    (bin_dir / "git").symlink_to(git)
    return tmp_path, bin_dir


def test_a_missing_pnpm_exits_2_with_zero_on_stdout(tmp_path):
    root, bin_dir = make_root(tmp_path)
    env = dict(os.environ)
    env["PATH"] = f"{bin_dir}:/usr/bin:/bin"

    result = subprocess.run(
        ["bash", str(SCRIPT)],
        cwd=root,
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )

    assert result.returncode == 2
    assert result.stdout.strip() == "0"
    assert "pnpm install failed" in result.stderr


def test_a_failed_playwright_install_names_the_pnpm_exec_step(tmp_path):
    root, bin_dir = make_root(tmp_path)
    (root / "shell" / "ui" / "node_modules").mkdir()
    pnpm = bin_dir / "pnpm"
    pnpm.write_text("#!/usr/bin/env bash\nexit 1\n")
    pnpm.chmod(0o755)
    env = dict(os.environ)
    env["PATH"] = f"{bin_dir}:/usr/bin:/bin"

    result = subprocess.run(
        ["bash", str(SCRIPT)],
        cwd=root,
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )

    assert result.returncode == 2
    assert result.stdout.strip() == "0"
    assert "pnpm exec playwright install chromium failed" in result.stderr
