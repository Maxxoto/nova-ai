"""R4: the repository gate runs the shell's Rust library suite.

Before this requirement ``scripts/autonomy/gate.sh`` checked only Python, so it
printed ``GATE: PASS`` on a tree where ``shell/src-tauri`` did not compile at all
(``resource path `resources/brain` doesn't exist``, and a stale ``spawn`` call in
the integration target). 120 Rust tests — the memory ranking, settings
round-trip, overlay geometry and supervisor state machine — were gated by
nothing.

Each test runs the real scripts against a throwaway layout with a stub ``cargo``
(and, for the gate, a stub ``uv``), so the whole sequence is exercised without a
toolchain, a build or the network.
"""

from __future__ import annotations

import os
import shutil
import subprocess
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
RUST_GATE = REPO / "scripts" / "autonomy" / "rust-gate.sh"
GATE = REPO / "scripts" / "autonomy" / "gate.sh"

PASSING_SUMMARY = (
    "test result: ok. 120 passed; 0 failed; 1 ignored; "
    "0 measured; 0 filtered out; finished in 0.03s"
)
FAILING_SUMMARY = (
    "test result: FAILED. 118 passed; 2 failed; 1 ignored; "
    "0 measured; 0 filtered out; finished in 0.05s"
)


def _cargo(bin_dir: Path, *, body: str, status: int) -> Path:
    """A stand-in for cargo: prints *body* and exits *status*."""
    bin_dir.mkdir(parents=True, exist_ok=True)
    cargo = bin_dir / "cargo"
    cargo.write_text(f"#!/usr/bin/env bash\ncat <<'CARGO_OUT'\n{body}\nCARGO_OUT\nexit {status}\n")
    cargo.chmod(0o755)
    return cargo


def _repo(tmp_path: Path) -> Path:
    """A minimal checkout: git root, the crate directory, the scripts."""
    root = tmp_path / "repo"
    (root / "scripts" / "autonomy").mkdir(parents=True)
    (root / "shell" / "src-tauri").mkdir(parents=True)
    for script in (RUST_GATE, GATE):
        shutil.copy(script, root / "scripts" / "autonomy" / script.name)
    subprocess.run(["git", "init", "-q"], cwd=root, check=True)
    return root


def _run(script: Path, root: Path, extra_path: Path, cargo: Path) -> subprocess.CompletedProcess[str]:
    env = dict(os.environ)
    env["PATH"] = f"{extra_path}{os.pathsep}{env['PATH']}"
    env["CARGO"] = str(cargo)
    return subprocess.run(
        ["bash", str(script)],
        cwd=root,
        capture_output=True,
        text=True,
        env=env,
    )


def test_rust_gate_prints_the_passed_count(tmp_path: Path) -> None:
    root = _repo(tmp_path)
    cargo = _cargo(tmp_path / "bin", body=PASSING_SUMMARY, status=0)

    result = _run(root / "scripts" / "autonomy" / "rust-gate.sh", root, tmp_path / "bin", cargo)

    assert result.returncode == 0, result.stdout + result.stderr
    assert result.stdout.strip() == "rust: 120 passed"


def test_rust_gate_fails_and_shows_the_output_when_a_test_fails(tmp_path: Path) -> None:
    root = _repo(tmp_path)
    body = "test memory::tests::something ... FAILED\n\n" + FAILING_SUMMARY
    cargo = _cargo(tmp_path / "bin", body=body, status=101)

    result = _run(root / "scripts" / "autonomy" / "rust-gate.sh", root, tmp_path / "bin", cargo)

    assert result.returncode == 1, result.stdout + result.stderr
    assert "rust: FAILED" in result.stdout
    assert "test memory::tests::something ... FAILED" in result.stdout


def test_rust_gate_fails_on_a_compile_error_with_no_summary(tmp_path: Path) -> None:
    root = _repo(tmp_path)
    body = (
        "error[E0061]: this function takes 2 arguments but 1 argument was supplied\n"
        "error: could not compile `nova-shell`"
    )
    cargo = _cargo(tmp_path / "bin", body=body, status=101)

    result = _run(root / "scripts" / "autonomy" / "rust-gate.sh", root, tmp_path / "bin", cargo)

    assert result.returncode == 1, result.stdout + result.stderr
    assert "rust: FAILED" in result.stdout
    assert "error[E0061]" in result.stdout


def test_rust_gate_names_the_missing_toolchain_instead_of_passing(tmp_path: Path) -> None:
    root = _repo(tmp_path)

    result = _run(
        root / "scripts" / "autonomy" / "rust-gate.sh",
        root,
        tmp_path / "bin",
        tmp_path / "nowhere" / "cargo",
    )

    assert result.returncode == 1, result.stdout + result.stderr
    assert "rust: " in result.stdout and "not found" in result.stdout


def _gate_layout(tmp_path: Path) -> Path:
    """The gate's other steps, stubbed: it must reach the Rust step."""
    root = _repo(tmp_path)
    (root / "scripts" / "verify_design_md.py").write_text("raise SystemExit(0)\n")
    uv = tmp_path / "bin" / "uv"
    uv.parent.mkdir(parents=True, exist_ok=True)
    uv.write_text("#!/usr/bin/env bash\nexit 0\n")
    uv.chmod(0o755)
    return root


def test_gate_runs_the_rust_suite_and_reports_it(tmp_path: Path) -> None:
    root = _gate_layout(tmp_path)
    cargo = _cargo(tmp_path / "bin", body=PASSING_SUMMARY, status=0)

    result = subprocess.run(
        ["bash", str(root / "scripts" / "autonomy" / "gate.sh")],
        cwd=root,
        capture_output=True,
        text=True,
        env={**os.environ, "PATH": f"{tmp_path / 'bin'}{os.pathsep}{os.environ['PATH']}", "CARGO": str(cargo)},
    )

    assert result.returncode == 0, result.stdout + result.stderr
    lines = [line for line in result.stdout.splitlines() if line.strip()]
    assert lines[-1] == "GATE: PASS"
    assert "rust: 120 passed" in lines


def test_gate_refuses_to_pass_when_the_rust_suite_fails(tmp_path: Path) -> None:
    root = _gate_layout(tmp_path)
    cargo = _cargo(tmp_path / "bin", body="error: could not compile `nova-shell`", status=101)

    result = subprocess.run(
        ["bash", str(root / "scripts" / "autonomy" / "gate.sh")],
        cwd=root,
        capture_output=True,
        text=True,
        env={**os.environ, "PATH": f"{tmp_path / 'bin'}{os.pathsep}{os.environ['PATH']}", "CARGO": str(cargo)},
    )

    assert result.returncode == 1, result.stdout + result.stderr
    assert "GATE: PASS" not in result.stdout
    assert "rust: FAILED" in result.stdout
