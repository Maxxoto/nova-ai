"""R3: packaging refuses to start without a staged brain, and never asks the
development config for one.

``scripts/package-shell.sh`` is the advertised DMG entry point. Before this
requirement the documented command was a bare ``tauri build``, whose build
script aborted unless someone had hand-made ``shell/src-tauri/resources/brain``
— a directory ``.gitignore`` keeps out of the tree, so a fresh checkout could
not package at all.

Each test runs the real script against a throwaway repository layout, so
``--check`` is exercised as a user would run it; nothing here builds or needs
the network.
"""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
SCRIPT = REPO / "scripts" / "package-shell.sh"
TAURI_DIR = REPO / "shell" / "src-tauri"
BRAIN_REL = "shell/src-tauri/resources/brain/brain"


def _layout(tmp_path: Path) -> Path:
    """A minimal repo tree: the script plus the bundle config it merges."""
    root = tmp_path / "repo"
    (root / "scripts").mkdir(parents=True)
    (root / "shell" / "src-tauri").mkdir(parents=True)
    shutil.copy(SCRIPT, root / "scripts" / "package-shell.sh")
    shutil.copy(
        TAURI_DIR / "tauri.bundle.conf.json",
        root / "shell" / "src-tauri" / "tauri.bundle.conf.json",
    )
    return root


def _check(root: Path) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["bash", str(root / "scripts" / "package-shell.sh"), "--check"],
        cwd=root,
        capture_output=True,
        text=True,
    )


def test_check_names_the_missing_brain_and_fails(tmp_path: Path) -> None:
    result = _check(_layout(tmp_path))

    assert result.returncode == 1, result.stdout + result.stderr
    assert f"package: missing {BRAIN_REL}" in result.stdout


def test_check_reports_ready_once_the_brain_is_staged(tmp_path: Path) -> None:
    root = _layout(tmp_path)
    brain = root / BRAIN_REL
    brain.parent.mkdir(parents=True)
    brain.touch()

    result = _check(root)

    assert result.returncode == 0, result.stdout + result.stderr
    assert "package: ready" in result.stdout


def test_the_brain_mapping_only_reaches_the_packaging_config() -> None:
    dev = json.loads((TAURI_DIR / "tauri.conf.json").read_text())
    bundle = json.loads((TAURI_DIR / "tauri.bundle.conf.json").read_text())

    assert "resources" not in dev["bundle"]
    assert bundle["bundle"]["resources"] == {"resources/brain": "brain"}


def test_root_readme_points_packaging_at_the_staged_brain_script() -> None:
    """The root README is the first place a new user is sent to build a
    release. Its old bare ``tauri build`` command skipped
    ``tauri.bundle.conf.json`` (so the DMG carried no brain), and the DMG
    section still said the brain was not bundled. Keep the advertised path on
    the script that checks the staged brain and merges the bundle config."""
    readme = (REPO / "README.md").read_text()
    release = readme.split("To build a release:", 1)[1].split(
        "Shell details are", 1
    )[0]

    assert "tauri-apps/cli" not in release
    assert "scripts/build-brain.sh" in release
    assert "make shell-package" in release
    assert "The brain sidecar is **not bundled**" not in readme


def test_build_hooks_keep_the_staged_brain_instead_of_rebuilding_it() -> None:
    """The packaging command runs its own check for the staged brain, so a
    Tauri build hook that deletes and re-freezes it turns a ready package into
    a network-bound rebuild and can leave the resource missing if it fails.
    The development config must run the frontend build only too, and every
    config the CLI auto-merges (including platform configs such as
    ``tauri.macos.conf.json``) is swept so none can re-add the harmful hook
    or override the shared build hook."""
    configs = {
        path.name: json.loads(path.read_text())
        for path in TAURI_DIR.glob("tauri*.conf.json")
    }

    assert "tauri.conf.json" in configs
    assert "tauri.bundle.conf.json" in configs
    assert configs["tauri.conf.json"]["build"]["beforeBuildCommand"] == {
        "script": "pnpm build",
        "cwd": "../ui",
    }
    for name, config in configs.items():
        assert "build-brain.sh" not in json.dumps(config), name
        if name != "tauri.conf.json":
            assert "beforeBuildCommand" not in config.get("build", {}), name


def test_packaging_only_passes_the_swept_bundle_config() -> None:
    """The hook sweep globs ``tauri*.conf.json`` inside src-tauri, so a config
    passed from another name or path would bypass it; the packaging script
    must keep naming only ``tauri.bundle.conf.json``, and that name must still
    fall inside the sweep."""
    configs = re.findall(r"--config\s+(\S+)", SCRIPT.read_text())
    assert configs == ["tauri.bundle.conf.json"]
    assert all(Path(name).match("tauri*.conf.json") for name in configs)


def _stub_npx(tmp_path: Path) -> tuple[Path, Path]:
    bin_dir = tmp_path / "bin"
    bin_dir.mkdir()
    args_file = tmp_path / "npx-args.txt"
    npx = bin_dir / "npx"
    npx.write_text('#!/usr/bin/env bash\nprintf "%s\\n" "$@" >> "$NOVA_TEST_ARGS"\n')
    npx.chmod(0o755)
    return bin_dir, args_file


def test_bundling_rejects_extra_arguments_instead_of_forwarding_them(tmp_path: Path) -> None:
    """Packaging accepts only ``--check`` or ``--bundle`` and must never pass a
    caller's extra arguments to the Tauri CLI, where another ``--config``
    would bypass the swept config set. Reject the command instead of silently
    dropping the flag, so a typo cannot quietly run the wrong mode."""
    root = _layout(tmp_path)
    brain = root / BRAIN_REL
    brain.parent.mkdir(parents=True)
    brain.touch()
    bin_dir, args_file = _stub_npx(tmp_path)

    result = subprocess.run(
        [
            "bash",
            str(root / "scripts" / "package-shell.sh"),
            "--bundle",
            "--config",
            "evil.conf.json",
        ],
        cwd=root,
        capture_output=True,
        text=True,
        env={
            **os.environ,
            "PATH": f"{bin_dir}:{os.environ['PATH']}",
            "NOVA_TEST_ARGS": str(args_file),
        },
    )

    assert result.returncode == 2, result.stdout + result.stderr
    assert "usage: scripts/package-shell.sh" in result.stderr
    assert not args_file.exists(), "npx must not run for rejected arguments"


def test_unknown_flag_is_rejected(tmp_path: Path) -> None:
    root = _layout(tmp_path)
    brain = root / BRAIN_REL
    brain.parent.mkdir(parents=True)
    brain.touch()
    bin_dir, args_file = _stub_npx(tmp_path)

    result = subprocess.run(
        ["bash", str(root / "scripts" / "package-shell.sh"), "--bundel"],
        cwd=root,
        capture_output=True,
        text=True,
        env={
            **os.environ,
            "PATH": f"{bin_dir}:{os.environ['PATH']}",
            "NOVA_TEST_ARGS": str(args_file),
        },
    )

    assert result.returncode == 2, result.stdout + result.stderr
    assert "usage: scripts/package-shell.sh" in result.stderr
    assert not args_file.exists(), "npx must not run for a typo flag"


def test_bundling_passes_only_the_swept_config_to_tauri(tmp_path: Path) -> None:
    root = _layout(tmp_path)
    brain = root / BRAIN_REL
    brain.parent.mkdir(parents=True)
    brain.touch()
    bin_dir, args_file = _stub_npx(tmp_path)

    result = subprocess.run(
        ["bash", str(root / "scripts" / "package-shell.sh"), "--bundle"],
        cwd=root,
        capture_output=True,
        text=True,
        env={
            **os.environ,
            "PATH": f"{bin_dir}:{os.environ['PATH']}",
            "NOVA_TEST_ARGS": str(args_file),
        },
    )

    assert result.returncode == 0, result.stdout + result.stderr
    assert args_file.read_text().splitlines() == [
        "--yes",
        "@tauri-apps/cli@2",
        "build",
        "--config",
        "tauri.bundle.conf.json",
    ]
