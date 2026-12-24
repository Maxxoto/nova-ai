#!/usr/bin/env bash
# Northstar for live-context-privacy
# (docs/prd/live-context-privacy.md).
#
# Prints one number on stdout: how many of the feature's three shipped
# guarantees hold — OS chrome and overlay windows are never eligible
# live-context candidates, an off-list change purges matching held frames
# immediately, and an ask snapshot never attaches frames from an off-listed
# app. Exits 0 only at the target (3); diagnostics stay on stderr.
set -uo pipefail

# shellcheck source=scripts/northstar/lib.sh
. "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

northstar_slug="live-context-privacy"

root="$(git rev-parse --show-toplevel)" || {
  echo 0
  exit 1
}
cd "$root" || {
  echo 0
  exit 1
}

n=0

list="$(cd shell/src-tauri && cargo test --lib -- --list 2>&1)" || {
  printf 'live-context-privacy northstar: cargo test --list failed, so no rust leg ran\n' >&2
  printf '%s\n' "$list" >&2
  list=""
}


northstar_rust_leg capture::tests::overlay_windows_are_not_candidate_windows \
  "OS chrome and overlays are never candidates"

northstar_rust_leg live_context::tests::off_list_change_purges_held_frames \
  "an off-list change purges held frames"

northstar_rust_leg live_context::tests::ask_snapshot_drops_off_listed_frames \
  "an ask snapshot drops off-listed frames"

echo "$n"
test "$n" -eq 3
