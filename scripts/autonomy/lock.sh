#!/usr/bin/env bash
# Single-run lock for the nova-ai autonomy loop.
#
#   lock.sh acquire   create the lock, or fail when another run holds a fresh one
#   lock.sh release   remove the lock (safe to call when absent)
#   lock.sh status    print the holder and age; always exits 0
#   lock.sh check     exit 1 when a fresh lock is held (read-only, for precheck)
#
# A lock older than LOCK_TTL_SECONDS is stolen, so a crashed run cannot wedge the
# loop. The contract that calls this is docs/autonomy/LOOP.md.
set -uo pipefail

ROOT="$(git rev-parse --show-toplevel 2>/dev/null)" || exit 2
cd "$ROOT" || exit 2

LOCK="docs/autonomy/.lock"
TTL_SECONDS="${LOCK_TTL_SECONDS:-3600}" # 60 minutes
NOW="$(date +%s)"

age_of() {
	if [ -f "$LOCK/started" ]; then
		local started
		started="$(head -n1 "$LOCK/started" 2>/dev/null)"
		case "$started" in
		'' | *[!0-9]*) started=0 ;;
		esac
		echo "$((NOW - started))"
	else
		echo 0
	fi
}

case "${1:-}" in
acquire)
	if ! mkdir "$LOCK" 2>/dev/null; then
		age="$(age_of)"
		if [ "$age" -lt "$TTL_SECONDS" ]; then
			echo "lock: held by pid $(cat "$LOCK/pid" 2>/dev/null || echo '?') for ${age}s" >&2
			exit 1
		fi
		rm -rf "$LOCK" 2>/dev/null
		mkdir "$LOCK" 2>/dev/null || exit 1
	fi
	printf '%s\n' "$NOW" >"$LOCK/started"
	printf '%s\n' "$$" >"$LOCK/pid"
	echo "lock: acquired"
	;;
release)
	rm -rf "$LOCK"
	echo "lock: released"
	;;
status)
	age="$(age_of)"
	if [ -d "$LOCK" ] && [ "$age" -lt "$TTL_SECONDS" ]; then
		echo "lock: held for ${age}s"
	else
		echo "lock: free"
	fi
	exit 0
	;;
check)
	age="$(age_of)"
	if [ -d "$LOCK" ] && [ "$age" -lt "$TTL_SECONDS" ]; then
		echo "lock: held for ${age}s" >&2
		exit 1
	fi
	echo "lock: free"
	exit 0
	;;
*)
	echo "usage: $0 acquire|release|status" >&2
	exit 2
	;;
esac
