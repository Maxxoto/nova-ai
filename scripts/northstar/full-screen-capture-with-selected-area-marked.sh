#!/usr/bin/env bash
# Northstar for full-screen-capture-with-selected-area-marked
# (docs/prd/full-screen-capture-with-selected-area-marked.md).
#
# Prints one number on stdout: how many of the feature's four end-to-end
# guarantees hold — the stored region image is the whole display frame, the
# selection is marked and the rest dimmed, the timeline thumbnail shows the
# selection, and the model-facing image is downscaled to at most 1568 px while
# the stored file stays untouched. Exits 0 only when the count equals the
# target (4); diagnostics stay on stderr.
set -uo pipefail

# shellcheck source=scripts/northstar/lib.sh
. "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

northstar_slug="full-screen-capture-with-selected-area-marked"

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
  printf '%s northstar: cargo test --list failed, so no rust leg ran\n' "$northstar_slug" >&2
  printf '%s\n' "$list" >&2
  list=""
}

northstar_rust_leg overlay::tests::region_keeps_the_whole_display \
  "the stored region image is the whole display frame"
northstar_rust_leg overlay::tests::selection_is_marked_and_the_rest_dimmed \
  "the selection is marked and the rest dimmed"
northstar_rust_leg timeline::tests::region_thumbnail_shows_the_selection \
  "the timeline thumbnail shows the selection"

out="$(uv run pytest -q \
  tests/unit/test_sidecar.py::test_capture_image_is_downscaled_for_the_model 2>&1)"
if printf '%s\n' "$out" | grep -qE '^1 passed([^0-9]|$)'; then
  n=$((n + 1))
else
  printf '%s northstar leg failed: model-facing image is downscaled\n%s\n' \
    "$northstar_slug" "$out" >&2
fi

echo "$n"
test "$n" -eq 4
