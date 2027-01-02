#!/usr/bin/env bash
# Northstar for live-conversation (docs/prd/live-conversation.md).
#
# Prints one number on stdout: how many of the feature's six shipped
# guarantees hold — configuration requires LiveKit and Resemble WebSocket
# credentials and refuses offline mode; the Tauri client joins a LiveKit room
# and exchanges audio; local STT serves final transcripts without cloud STT;
# the agent calls the existing brain tools, memory and citations across turns;
# barge-in silences playback and aborts the turn; and the UI shows an explicit
# live session with a captured screenshot. Exits 0 only at the target (6);
# diagnostics stay on stderr.
set -uo pipefail

# shellcheck source=scripts/northstar/lib.sh
. "$(dirname "${BASH_SOURCE[0]}")/lib.sh"

northstar_slug="live-conversation"

root="$(git rev-parse --show-toplevel)" || {
  echo 0
  exit 1
}
cd "$root" || {
  echo 0
  exit 1
}

n=0

py_leg() {
  local what="$1" expected="$2" out
  shift 2
  if out="$(uv run pytest -q "$@" --disable-warnings 2>&1)" &&
    printf '%s\n' "$out" | grep -qE "(^|[^0-9])${expected} passed([^0-9]|$)"; then
    return 0
  fi
  printf '%s northstar leg failed: %s\n%s\n' "$northstar_slug" "$what" "$out" >&2
  return 1
}

# Playwright lives in shell/ui's gitignored node_modules; install offline from
# the local pnpm store when a fresh worktree does not have it yet. Its output is
# diagnostics, never the metric.
if [ ! -d shell/ui/node_modules ]; then
  pnpm --dir shell/ui install --offline --frozen-lockfile >&2 ||
    printf '%s northstar: offline pnpm install failed\n' "$northstar_slug" >&2
fi

ui_ok=0
ui_name="starting a live conversation reaches the shell and survives collapsing the panel"
if out="$(cd shell/ui && pnpm exec playwright test tests/live-conversation.spec.ts -g "$ui_name" 2>&1)" &&
  grep -qF '✓' <<<"$out" &&
  grep -qF "$ui_name" <<<"$out" &&
  grep -qE '(^|[^0-9])1 passed([^0-9]|$)' <<<"$out"; then
  ui_ok=1
else
  printf '%s northstar leg failed: playwright "%s"\n%s\n' "$northstar_slug" "$ui_name" "$out" >&2
fi

list="$(cd shell/src-tauri && cargo test --lib -- --list 2>&1)" || {
  printf '%s northstar: cargo test --list failed, so no rust leg ran\n' "$northstar_slug" >&2
  printf '%s\n' "$list" >&2
  list=""
}

# 1. Configuration requires LiveKit and Resemble WebSocket credentials and
#    refuses to open a session while offline mode is on.
if py_leg "configuration guardrails" 6 tests/unit/test_live_voice_config.py &&
  northstar_rust_test live_conversation::tests::config_requires_credentials_and_a_websocket_url &&
  northstar_rust_test live_conversation::tests::config_refuses_offline_before_reading_any_secret; then
  n=$((n + 1))
else
  printf '%s northstar leg failed: required credentials and offline refusal\n' "$northstar_slug" >&2
fi

# 2. The Tauri client joins the configured room, publishes microphone audio,
#    plays the agent track, and survives panel collapse.
if py_leg "live client room join and audio exchange" 3 tests/unit/test_live_client.py &&
  northstar_rust_test live_conversation::tests::session_starts_the_client_and_reports_live_until_stopped &&
  northstar_rust_test live_conversation::tests::panel_hide_and_collapse_never_stop_the_live_session &&
  [ "$ui_ok" -eq 1 ]; then
  n=$((n + 1))
else
  printf '%s northstar leg failed: client joins the room and exchanges audio across collapse\n' "$northstar_slug" >&2
fi

# 3. Endpointed turns are transcribed through the local Whisper/Parakeet bridge
#    with no cloud STT provider.
if py_leg "local STT adapter" 2 tests/unit/test_live_stt_bridge.py; then
  n=$((n + 1))
else
  printf '%s northstar leg failed: local STT serves final transcripts without cloud STT\n' "$northstar_slug" >&2
fi

# 4. Live turns run through the existing sidecar brain for tools, memory,
#    capture context and citation guard across turns.
if py_leg "sidecar brain bridge" 1 tests/unit/test_live_brain_bridge.py; then
  n=$((n + 1))
else
  printf '%s northstar leg failed: sidecar brain owns tools, memory and citations across turns\n' "$northstar_slug" >&2
fi

# 5. Barge-in silences playback within 200 ms, discards late chunks and aborts
#    the active turn.
if py_leg "barge-in controller" 2 tests/unit/test_live_barge_in.py; then
  n=$((n + 1))
else
  printf '%s northstar leg failed: barge-in silences playback and aborts the turn\n' "$northstar_slug" >&2
fi

# 6. The panel shows an explicit live-session state with a visible Stop control
#    and the PRD links the captured screenshot on disk.
image="$(
  grep -oE '\]\(((\./)?(docs/|\.\./)evidence/[^)]*live-conversation/ui-live-conversation\.png)\)' \
    docs/prd/live-conversation.md 2>/dev/null |
    sed -E 's/^\]\((.*)\)$/\1/' |
    tail -n 1
)"
image_path="$image"
case "$image" in
  ../*) image_path="docs/prd/$image" ;;
  ./*) image_path="${image#./}" ;;
esac
if [ "$ui_ok" -eq 1 ] && [ -n "$image" ] && [ -f "$image_path" ] && [ -s "$image_path" ]; then
  n=$((n + 1))
else
  printf '%s northstar leg failed: explicit live UI state and captured screenshot (%s)\n' "$northstar_slug" "${image:-no link}" >&2
fi

echo "$n"
test "$n" -eq 6
