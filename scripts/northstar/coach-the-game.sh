#!/usr/bin/env bash
# Northstar for coach-the-game (docs/prd/coach-the-game.md).
#
# Prints one number on stdout: how many of the feature's seven shipped
# guarantees hold. R7's HUD screenshot is blocked and is not counted. Exits 0
# only when the count equals the target (7); each failed leg is named on stderr.
set -uo pipefail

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
listed=$?
if [ "$listed" -ne 0 ]; then
  printf 'coach-the-game northstar: cargo test --list failed, so no rust leg ran\n' >&2
  printf '%s\n' "$list" >&2
  list=""
fi

rust_leg() {
  local label="$1"
  shift
  [ "$#" -gt 0 ] || return 1
  local ok=1 t out=""
  for t in "$@"; do
    if ! grep -qx "$t: test" <<<"$list"; then
      printf 'coach-the-game northstar leg failed: %s (%s is not listed)\n' "$label" "$t" >&2
      ok=0
      continue
    fi
    if out="$(cd shell/src-tauri && cargo test --lib --quiet "$t" -- --exact 2>&1)" &&
      grep -q 'test result: ok\. 1 passed; 0 failed' <<<"$out"; then
      continue
    fi
    printf 'coach-the-game northstar leg failed: %s (%s did not pass)\n' "$label" "$t" >&2
    printf '%s\n' "$out" >&2
    ok=0
  done
  [ "$ok" -eq 1 ] && n=$((n + 1))
}

rust_leg "frame budget and drop record" \
  watcher::tests::watcher_respects_its_frame_budget
rust_leg "focus backoff" \
  watcher::tests::watcher_idles_when_the_window_loses_focus
rust_leg "ask from buffered frames, no crop" \
  ask::tests::ask_uses_the_buffered_frames
rust_leg "answer mode round-trips through settings" \
  settings::tests::hud_mode_round_trips_through_settings
rust_leg "guide link opens only http(s)" \
  watcher::tests::guide_link_opens_only_http_urls
rust_leg "tray mark, stop drops buffer, no store write" \
  watcher::tests::stopping_the_watch_drops_the_buffer

out="$(uv run pytest -q tests/unit/test_sidecar.py::test_watch_frames_travel_inline_to_the_model --disable-warnings 2>&1)"
if grep -q '^1 passed' <<<"$out"; then
  n=$((n + 1))
else
  printf 'coach-the-game northstar leg failed: sidecar inline watch frames\n' >&2
  printf '%s\n' "$out" >&2
fi

echo "$n"
test "$n" -eq 7
