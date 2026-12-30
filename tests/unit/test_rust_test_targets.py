"""Every Rust test target must compile, not only the library and sidecar ones.

Kept out of ``test_package_shell.py`` so the restore-the-shell-build northstar's
packaging leg measures packaging alone and stays independent of the Rust
compilation legs; the repository gate still runs this file.
"""

from __future__ import annotations

import subprocess
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
TAURI_DIR = REPO / "shell" / "src-tauri"


def test_every_rust_test_target_compiles() -> None:
    """`make shell-test` is the advertised Rust suite, so every target Cargo
    builds for `cargo test` — library, integration tests and examples — must
    compile against the current crate API, not only the library and sidecar
    targets the northstar names. A stale `tests/capture_store.rs` or
    `examples/meeting_probe.rs` made `make shell-test` fail before a single
    test ran. The repository gate's `uv run pytest -q` collects this file from
    the repository root."""
    result = subprocess.run(
        ["cargo", "test", "--no-run"],
        cwd=TAURI_DIR,
        capture_output=True,
        text=True,
    )
    assert result.returncode == 0, result.stdout + result.stderr
