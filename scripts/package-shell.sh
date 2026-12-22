#!/usr/bin/env bash
# Bundle the Ruoxi shell into an unsigned .dmg, refusing to start when the
# frozen Python brain is not staged.
#
# The brain mapping lives in shell/src-tauri/tauri.bundle.conf.json, which is
# merged here with `tauri build --config`, so the config every `cargo`
# invocation reads (tauri.conf.json) declares no bundle resource and a fresh
# checkout compiles without a directory git ignores. Stage the brain first:
#
#   scripts/build-brain.sh     # freezes it into shell/src-tauri/resources/brain
#   scripts/package-shell.sh   # check, then bundle
#
# Contract: docs/prd/restore-the-shell-build.md (R3)
set -euo pipefail
cd "$(dirname "$0")/.."

BRAIN="shell/src-tauri/resources/brain/brain"
BUNDLE_CONFIG="shell/src-tauri/tauri.bundle.conf.json"

# Prints one line and returns 1 when the bundle cannot be produced, so --check
# is the cheap question and the bundling path shares the same gate.
check() {
  if [ ! -f "$BRAIN" ]; then
    echo "package: missing $BRAIN"
    return 1
  fi
  if [ ! -f "$BUNDLE_CONFIG" ]; then
    echo "package: missing $BUNDLE_CONFIG"
    return 1
  fi
  echo "package: ready"
}

usage() {
  echo "usage: scripts/package-shell.sh [--check|--bundle]" >&2
  exit 2
}

[ "$#" -le 1 ] || usage

case "${1:-}" in
  --check)
    check
    ;;
  ""|--bundle)
    check
    cd shell/src-tauri
    # No feature flags: the crate's defaults include `metal`, so the bundle
    # carries the GPU path (RFC-0012 §4.2).
    npx --yes @tauri-apps/cli@2 build --config tauri.bundle.conf.json
    ;;
  *)
    usage
    ;;
esac
