#!/usr/bin/env bash
# Orca automation precheck for the nova-ai feature loop.
#
# Exit 0  -> the loop has a job right now (work, publish or propose); run it.
# Exit 1+ -> skip this fire: peak hours, a run in flight, a stop switch, or an
#            open PRD proposal already waiting for review.
#
# Read-only: it fetches refs and asks GitHub for pull-request state, nothing else.
# Contract: docs/autonomy/LOOP.md
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)" || exit 1
cd "$ROOT" || exit 1
# shellcheck source=config.sh
. "$ROOT/scripts/autonomy/config.sh"

# 1. Operator stop switch.
if [ -f docs/autonomy/STOP ]; then
	echo "precheck: docs/autonomy/STOP present, skipping" >&2
	exit 1
fi

# 2. Off-peak window on the WIB clock. Its chatter goes to stderr: stdout is
#    the job, and a caller parses it.
if ! python3 scripts/autonomy/offpeak.py >&2; then
	exit 1
fi

# 3. One run at a time.
if ! bash scripts/autonomy/lock.sh check >&2; then
	echo "precheck: another run is in flight, skipping" >&2
	exit 1
fi

# 4. Fresh refs: the answer depends on what is on stage, main and the fork.
git fetch --quiet --prune origin 2>/dev/null || echo "precheck: origin fetch failed" >&2
if git remote get-url fork >/dev/null 2>&1; then
	git_for_fork fetch --quiet --prune fork 2>/dev/null || echo "precheck: fork fetch failed" >&2
fi

# 5. Is there a job to do? The PRDs may live on the backlog branch rather than
#    on the feature base, so the answer is read from whichever ref carries them.
prd_rev="$(python3 scripts/autonomy/features.py backlog-ref)" || prd_rev=""
if [ -z "$prd_rev" ]; then
	prd_rev="origin/$(read_config FEATURE_BASE)"
fi
next="$(python3 scripts/autonomy/features.py next --rev "$prd_rev" 2>&1)"
status=$?
if [ "$status" -ne 0 ]; then
	echo "precheck: no job this fire ($prd_rev), skipping" >&2
	printf '%s\n' "$next" >&2
	exit 1
fi

printf 'precheck: backlog %s\n' "$prd_rev" >&2
printf '%s\n' "$next"
exit 0
