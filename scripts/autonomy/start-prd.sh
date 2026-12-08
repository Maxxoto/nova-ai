#!/usr/bin/env bash
# Start a PRD proposal: cut prd/<slug> from the ref that carries the backlog.
#
#   start-prd.sh <slug>
#
# The branch is cut from the backlog itself (or from the feature base once the
# backlog is merged into it), so docs/templates/prd.md and docs/prd/ are on the
# branch before the run writes anything. The run then researches one gap, writes
# docs/prd/<slug>.md, and calls publish-prd.sh.
#
# Exit codes: 0 ready, 2 bad input, 3 dirty tree or branch failure,
#             6 no ref carries the backlog, 7 that PRD or branch already exists.
# Contract: docs/autonomy/LOOP.md
set -uo pipefail

ROOT="$(git rev-parse --show-toplevel 2>/dev/null)" || exit 2
cd "$ROOT" || exit 2

SCRIPT_DIR="$ROOT/scripts/autonomy"
# shellcheck source=config.sh
. "$SCRIPT_DIR/config.sh"

slug="${1:-}"
[ -n "$slug" ] || {
	echo "usage: start-prd.sh <slug>" >&2
	exit 2
}
case "$slug" in
*[!a-z0-9-]* | -* | *-)
	echo "start-prd: <slug> must be lowercase words joined by single dashes" >&2
	exit 2
	;;
esac

prefix="$(read_config PRD_BRANCH_PREFIX)"
prefix="${prefix:-prd/}"
branch="${prefix}${slug}"

# 1. The backlog itself: where the template and the PRD directory live. Fetched
#    first, so a branch pushed by another run is visible to this one.
git fetch --quiet --prune origin 2>/dev/null || echo "start-prd: origin fetch failed, continuing" >&2
git_for_fork fetch --quiet --prune fork 2>/dev/null || echo "start-prd: fork fetch failed, continuing" >&2
backlog_ref="$(python3 "$SCRIPT_DIR/features.py" backlog-ref)" || backlog_ref=""
if [ -z "$backlog_ref" ]; then
	echo "start-prd: no ref carries docs/prd/; set BACKLOG_BRANCH in docs/autonomy/config.env" >&2
	exit 6
fi

# 2. One proposal per feature: a PRD that already exists is reviewed, not rewritten.
if git cat-file -e "$backlog_ref:docs/prd/$slug.md" 2>/dev/null; then
	echo "start-prd: docs/prd/$slug.md already exists on $backlog_ref - propose a different gap" >&2
	exit 7
fi
for ref in "refs/heads/$branch" "refs/remotes/fork/$branch" "refs/remotes/origin/$branch"; do
	if git show-ref --verify --quiet "$ref"; then
		echo "start-prd: $branch already exists ($ref) - propose a different gap" >&2
		exit 7
	fi
done

# 3. A dirty tree means a previous run stopped mid-edit: finish it, never stack.
if [ -n "$(git status --porcelain --untracked-files=no)" ]; then
	echo "start-prd: working tree is dirty, refusing to switch branches" >&2
	git status --short --untracked-files=no >&2
	exit 3
fi

if ! git checkout --no-track -b "$branch" "$backlog_ref"; then
	echo "start-prd: cannot cut $branch from $backlog_ref" >&2
	exit 3
fi
if [ ! -f docs/templates/prd.md ] || [ ! -d docs/prd ]; then
	echo "start-prd: $backlog_ref carries no docs/templates/prd.md or docs/prd/" >&2
	exit 6
fi

echo "start-prd: ready on $branch (backlog $backlog_ref)"
echo "start-prd: write docs/prd/$slug.md from docs/templates/prd.md, then run:"
echo "start-prd:   bash scripts/autonomy/publish-prd.sh $slug"
