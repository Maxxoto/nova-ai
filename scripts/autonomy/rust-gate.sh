#!/usr/bin/env bash
# The Rust step of the repository gate: run the shell crate's library suite.
#
# Prints exactly one line on success — `rust: <n> passed` — because that is the
# line docs/prd/restore-the-shell-build.md (R4) names, and nothing else is
# parsed. On failure it prints the compiler or test output that explains why and
# exits 1, so a crate that does not compile can never let `GATE: PASS` through.
#
# Only `--lib` runs. `tests/sidecar_integration.rs` spawns a real Python sidecar
# and its `uv --with pydantic` fallback needs the network; the loop's gate is
# deterministic, and the PRD lists that target as out of scope.
#
# `$CARGO` overrides the binary, which is how the tests drive this script
# without a toolchain. cargo itself honours the same variable.
#
# Contract: docs/prd/restore-the-shell-build.md (R4)
set -uo pipefail

CARGO="${CARGO:-cargo}"
CRATE_DIR="shell/src-tauri"

ROOT="$(git rev-parse --show-toplevel 2>/dev/null)" || {
  echo "rust: not inside a git checkout"
  exit 2
}
cd "$ROOT" || exit 2

if [ ! -d "$CRATE_DIR" ]; then
  echo "rust: missing $CRATE_DIR"
  exit 1
fi

if ! command -v "$CARGO" >/dev/null 2>&1; then
  echo "rust: $CARGO not found — install Rust (https://rustup.rs) to run the shell suite"
  exit 1
fi

OUTPUT="$(cd "$CRATE_DIR" && "$CARGO" test --lib 2>&1)"
STATUS=$?

# `test result: ok. 120 passed; 0 failed; 1 ignored; ...` — one count per run.
SUMMARY="$(printf '%s\n' "$OUTPUT" | sed -n 's/^test result: \(.*\)$/\1/p' | tail -n 1)"

# A build error prints no summary at all; a failed test prints one that does not
# start with `ok.`. Both must show their output: this line is the only proof a
# `shell` requirement has that the crate builds.
case "$SUMMARY" in
  ok.*) ;;
  *)
    printf '%s\n' "$OUTPUT"
    echo "rust: FAILED — cargo test --lib exited $STATUS without a passing summary"
    exit 1
    ;;
esac

PASSED="$(printf '%s\n' "$SUMMARY" | sed -n 's/^ok\. \([0-9][0-9]*\) passed;.*/\1/p')"
FAILED="$(printf '%s\n' "$SUMMARY" | sed -n 's/.* \([0-9][0-9]*\) failed;.*/\1/p')"

if [ "$STATUS" -ne 0 ] || [ -z "$PASSED" ] || [ "${FAILED:-0}" != "0" ]; then
  printf '%s\n' "$OUTPUT"
  echo "rust: FAILED — cargo test --lib exited $STATUS ($SUMMARY)"
  exit 1
fi

echo "rust: $PASSED passed"
