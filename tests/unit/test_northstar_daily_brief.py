"""The daily-brief retirement northstar stays complete and stays wired in.

The guard is a checked-in script, so the repository gate runs it here. The
temporary-tree tests prove its two claims: a research-assistant brief does not
trip it, and a daily-brief surface does.
"""

from __future__ import annotations

import subprocess
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
SCRIPT = REPO / "scripts" / "verify-northstar-daily-brief.sh"


def run_guard(root: Path) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["bash", str(SCRIPT)],
        cwd=root,
        capture_output=True,
        text=True,
        check=False,
    )


def make_retired_tree(root: Path) -> None:
    for relative in (
        "shell/src-tauri/src/tray.rs",
        "shell/src-tauri/src/panel.rs",
        "shell/ui/src/App.tsx",
        "shell/ui/scripts/capture-design-screens.mjs",
        "src/app/interfaces/sidecar/server.py",
        "tests/unit/test_sidecar.py",
    ):
        path = root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("// no brief surface here\n")

    subprocess.run(["git", "init", "-q"], cwd=root, check=True)
    subprocess.run(["git", "add", "."], cwd=root, check=True)


def test_the_retirement_northstar_holds_on_this_checkout():
    result = run_guard(REPO)

    assert result.returncode == 0, result.stderr
    assert result.stdout.strip() == "3"


def test_the_guard_ignores_a_research_brief_in_the_tray_and_panel(tmp_path):
    make_retired_tree(tmp_path)
    tray = tmp_path / "shell" / "src-tauri" / "src" / "tray.rs"
    tray.write_text("// research brief belongs to research-assistant\n")

    result = run_guard(tmp_path)

    assert result.returncode == 0, result.stderr
    assert result.stdout.strip() == "3"


def test_the_guard_catches_a_daily_brief_surface_in_the_tray(tmp_path):
    make_retired_tree(tmp_path)
    tray = tmp_path / "shell" / "src-tauri" / "src" / "tray.rs"
    tray.write_text('MenuEntry::new("Daily brief", open_daily_brief)\n')

    result = run_guard(tmp_path)

    assert result.returncode != 0
    assert result.stdout.strip() == "2"
