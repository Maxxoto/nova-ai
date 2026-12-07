#!/usr/bin/env bash
# Switch the active `gh` account for the automation, and put it back.
#
#   gh-account.sh use          switch to the configured account, print the previous login
#   gh-account.sh as <login>   switch to a named account, print the previous login
#   gh-account.sh restore <login>
#   gh-account.sh current      print the active login
#
# GitHub identity is global `gh` state, so a run always restores the account it
# found. Contract: docs/autonomy/LOOP.md
set -uo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=config.sh
. "$SCRIPT_DIR/config.sh"

current() {
	gh api user --jq .login 2>/dev/null || echo unknown
}

switch_to() {
	local account="$1"
	[ -n "$account" ] || {
		echo "gh-account: no account given" >&2
		exit 2
	}
	local before
	before="$(current)"
	if [ "$before" = "$account" ]; then
		echo "$before"
		return 0
	fi
	gh auth switch --user "$account" >/dev/null 2>&1 || {
		echo "gh-account: cannot switch gh to $account" >&2
		exit 1
	}
	echo "$before"
}

case "${1:-}" in
use)
	switch_to "$(read_config GH_ACCOUNT)"
	;;
as)
	switch_to "${2:-}"
	;;
restore)
	before="${2:-}"
	if [ -n "$before" ] && [ "$before" != "$(current)" ] && [ "$before" != "unknown" ]; then
		gh auth switch --user "$before" >/dev/null 2>&1 || true
	fi
	;;
current)
	current
	;;
*)
	echo "usage: $0 use|restore <login>|current" >&2
	exit 2
	;;
esac
