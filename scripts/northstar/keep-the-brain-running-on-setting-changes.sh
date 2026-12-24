#!/usr/bin/env bash
# Northstar for keep-the-brain-running-on-setting-changes
# (docs/prd/keep-the-brain-running-on-setting-changes.md).
#
# Prints one number on stdout: how many brain recycles the shipping listener
# path requests while Answer length is flipped Short → Normal → Short through
# the saved profile and its serialized settings:changed payload. Target 0;
# diagnostics stay on stderr.
set -uo pipefail

root="$(git rev-parse --show-toplevel)" || {
  printf '%s\n' -1
  exit 1
}
cd "$root" || {
  printf '%s\n' -1
  exit 1
}

out="$(cd shell/src-tauri && cargo test --lib --quiet \
  settings::tests::northstar_answer_length_toggle_does_not_recycle -- --exact --nocapture 2>&1)"
status=$?

recycles="$(printf '%s\n' "$out" | grep -oE 'NORTHSTAR_RECYCLES=[0-9]+' | tail -n 1 | cut -d= -f2 || true)"
if [ -z "${recycles:-}" ]; then
  printf 'keep-the-brain-running-on-setting-changes northstar: measurement test produced no count\n' >&2
  printf '%s\n' "$out" >&2
  printf '%s\n' -1
  exit 1
fi

echo "$recycles"
test "$status" -eq 0 && test "$recycles" -eq 0
