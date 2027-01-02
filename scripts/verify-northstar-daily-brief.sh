#!/usr/bin/env bash
# Northstar for daily-brief (docs/prd/daily-brief.md).
#
# Prints one number on stdout: how many of the retired brief's three surfaces
# are confirmed absent from the shipping app. Exits 0 only when the count
# equals the target (3).
#
# Each leg fails closed: a missing tracked path, a git error, or a match counts
# the surface as still present. The tray/panel and React legs are scoped to
# daily-brief names (and a brief/ directory in the UI), so the separate
# research-assistant result brief does not trip them.
set -uo pipefail

root="$(git rev-parse --show-toplevel)" || {
  echo 0
  exit 1
}
cd "$root" || {
  echo 0
  exit 1
}

present() {
  test -e "$1" || return 1
  if test -d "$1"; then
    test -n "$(git ls-files -- "$1")"
  else
    git ls-files --error-unmatch "$1" >/dev/null 2>&1
  fi
}

nomatch() {
  git grep -q "$@"
  rc=$?
  test "$rc" -eq 1
}

n=0

# Rust: the brief module, tray line and card window.
if present shell/src-tauri/src &&
  present shell/src-tauri/src/tray.rs &&
  present shell/src-tauri/src/panel.rs &&
  test ! -e shell/src-tauri/src/brief.rs &&
  nomatch -E -i 'crate::brief|mod brief;|daily[ _-]brief' -- shell/src-tauri/src &&
  nomatch -E -i 'DailyBrief|BriefCard|daily[ _-]brief|brief[ _-](card|line|window)' -- \
    shell/src-tauri/src/tray.rs shell/src-tauri/src/panel.rs; then
  n=$((n + 1))
fi

# React: the brief card and capture view.
if present shell/ui/src &&
  present shell/ui/scripts &&
  test ! -e shell/ui/src/components/brief/DailyBrief.tsx &&
  nomatch -E -i 'DailyBrief|components/brief|view=brief|daily[ _-]brief' -- \
    shell/ui/src shell/ui/scripts &&
  files=$(git ls-files -- shell/ui/src) &&
  ! printf '%s\n' "$files" | grep -E -i '(^|/)(brief/|[^/]*daily[ _-]?brief)' >/dev/null; then
  n=$((n + 1))
fi

# Sidecar: the session.brief method and its parser. The tests leg skips this
# guard's own test file so naming the removed method there cannot trip it.
if present src/app/interfaces/sidecar &&
  present tests &&
  nomatch -E -i '"session\.(daily_)?brief"|async def _brief|_parse_brief_json|daily[ _-]brief' -- \
    src/app/interfaces/sidecar &&
  nomatch -E -i '"session\.(daily_)?brief"|async def _brief|_parse_brief_json' -- \
    tests ':(exclude)tests/unit/test_northstar_daily_brief.py'; then
  n=$((n + 1))
fi

echo "$n"
test "$n" -eq 3
