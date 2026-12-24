#!/usr/bin/env bash
# Northstar for distinguish-duplicate-meeting-notes
# (docs/prd/distinguish-duplicate-meeting-notes.md).
#
# Prints one number on stdout: how many of the feature's three shipped
# guarantees hold on this tree. Exits 0 only when the count equals the target
# (3); each failed leg is named on stderr so a red metric can be diagnosed.
set -uo pipefail

# shellcheck source=scripts/northstar/lib.sh
. "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

northstar_slug="distinguish-duplicate-meeting-notes"

root="$(git rev-parse --show-toplevel)" || {
  echo 0
  exit 1
}
cd "$root" || {
  echo 0
  exit 1
}

n=0
list="$(cd shell/src-tauri && cargo test --lib -- --list 2>&1)"
if [ $? -ne 0 ]; then
  printf 'distinguish-duplicate-meeting-notes northstar: cargo test --list failed, so none of the three legs ran\n' >&2
  printf '%s\n' "$list" >&2
  list=""
fi

northstar_rust_leg mcp::tests::duplicate_titled_sections_are_listed_with_positions \
  "duplicate-titled sections listed with distinct positions"

northstar_rust_leg mcp::tests::duplicate_titled_sections_are_readable_by_position \
  "duplicate-titled sections readable by position"

northstar_rust_leg mcp::tests::duplicate_title_read_refuses_ambiguity \
  "duplicate-title read refuses ambiguity"

echo "$n"
test "$n" -eq 3
