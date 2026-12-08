#!/usr/bin/env bash
# Repository gate for the nova-ai feature loop.
#
# Prints "GATE: PASS" only when every baseline check exits 0, including the
# shell crate's Rust library suite (`rust: <n> passed`, scripts/autonomy/
# rust-gate.sh). A requirement that touches the UI or packages the app also
# names its own build command in its PRD; that command is run in addition to
# this one, never instead of it.
#
# Contract: docs/autonomy/LOOP.md
set -uo pipefail

ROOT="$(git rev-parse --show-toplevel 2>/dev/null)" || exit 2
cd "$ROOT" || exit 2

uv run pytest -q || exit 1
uv run python -c "import app.interfaces.sidecar" || exit 1
python3 scripts/verify_design_md.py || exit 1

# The Rust suite a `shell` requirement is developed against. Prints
# `rust: <n> passed` and fails on any compile error, so a crate that does not
# build cannot sit behind a green gate.
bash scripts/autonomy/rust-gate.sh || exit 1

echo "GATE: PASS"
