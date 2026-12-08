#!/usr/bin/env bash
# Cut (or resume) the feature branch for one PRD and carry its dependencies.
#
#   start-feature.sh <slug>
#
# The branch is cut from origin/<base> (config.env FEATURE_BASE, default stage).
# A dependency that is not already contained in the base is merged in from the
# fork first, so a feature is always developed on top of the features it needs.
#
# Exit codes: 0 ready, 2 bad input, 3 dirty tree or branch failure,
#             4 a dependency has no PRD or no fetchable branch, 5 a merge
#             conflicted, 6 the PRD exists on no ref at all.
# Contract: docs/autonomy/LOOP.md
set -uo pipefail

ROOT="$(git rev-parse --show-toplevel 2>/dev/null)" || exit 2
cd "$ROOT" || exit 2

SCRIPT_DIR="$ROOT/scripts/autonomy"
# shellcheck source=config.sh
. "$SCRIPT_DIR/config.sh"

slug="${1:-}"
[ -n "$slug" ] || {
	echo "usage: start-feature.sh <slug>" >&2
	exit 2
}

# ---------------------------------------------------------------------------
# 1. Resolve everything while the worktree still holds the PRDs. A feature
#    branch is cut from the base, and the base may not carry these files yet.
branch="$(python3 "$SCRIPT_DIR/features.py" get "$slug" branch)" || exit 2
base="$(python3 "$SCRIPT_DIR/features.py" get "$slug" base)" || exit 2
[ -n "$branch" ] && [ -n "$base" ] || {
	echo "start-feature: no PRD named $slug in docs/prd" >&2
	exit 2
}

deps="$(python3 "$SCRIPT_DIR/features.py" deps "$slug")" || {
	echo "start-feature: cannot read the dependencies of $slug" >&2
	exit 4
}
dep_pairs=""
while IFS= read -r dep; do
	[ -n "$dep" ] || continue
	dep_branch="$(python3 "$SCRIPT_DIR/features.py" get "$dep" branch)" || exit 4
	[ -n "$dep_branch" ] || {
		echo "start-feature: dependency $dep has no PRD in docs/prd" >&2
		exit 4
	}
	dep_pairs="${dep_pairs}${dep} ${dep_branch}"$'\n'
done <<<"$deps"

# ---------------------------------------------------------------------------
# 2. A dirty tree means a previous run stopped mid-edit: finish or discard it,
#    never stack a new branch on top of it.
if [ -n "$(git status --porcelain --untracked-files=no)" ]; then
	echo "start-feature: working tree is dirty, refusing to switch branches" >&2
	git status --short --untracked-files=no >&2
	exit 3
fi

# ---------------------------------------------------------------------------
# 3. The fork is where this loop pushes; add it once per clone.
if ! git remote get-url fork >/dev/null 2>&1; then
	git remote add fork "https://github.com/$(read_config FORK_REPO).git" || exit 3
fi
git fetch --quiet --prune origin || exit 3
git_for_fork fetch --quiet --prune fork || echo "start-feature: fork fetch failed, continuing" >&2

# The backlog may live on its own branch, and a feature branch cut from the base
# will not carry these scripts. Resolve the ref now, while the worktree still has
# features.py, so step 4 can carry it after the switch.
backlog_ref="$(python3 "$SCRIPT_DIR/features.py" backlog-ref)" || backlog_ref=""

# ---------------------------------------------------------------------------
# 4. Resume the branch if it exists anywhere, otherwise cut it from the base.
if git show-ref --verify --quiet "refs/heads/$branch"; then
	echo "start-feature: resuming $branch"
	git checkout "$branch" || exit 3
elif git show-ref --verify --quiet "refs/remotes/fork/$branch"; then
	echo "start-feature: resuming $branch from the fork"
	git checkout --no-track -b "$branch" "fork/$branch" || exit 3
else
	echo "start-feature: cutting $branch from origin/$base"
	git checkout --no-track -b "$branch" "origin/$base" || exit 3
fi

# The PRD must exist on this branch, or this run cannot read its requirements.
# It may still live on the backlog branch: carry that branch instead of waiting
# for its pull request to merge, so no run is ever parked on a review.
if [ ! -f "docs/prd/$slug.md" ]; then
	if [ -z "$backlog_ref" ]; then
		echo "start-feature: docs/prd/$slug.md is not on $branch and no ref carries the backlog" >&2
		echo "start-feature: set BACKLOG_BRANCH in docs/autonomy/config.env or merge the backlog PR into $base" >&2
		exit 6
	fi
	echo "start-feature: carrying the backlog from $backlog_ref"
	if ! git merge --no-edit -m "chore: carry the backlog from $backlog_ref" "$backlog_ref"; then
		git merge --abort
		echo "start-feature: $backlog_ref conflicts with $branch" >&2
		exit 5
	fi
	if [ ! -f "docs/prd/$slug.md" ]; then
		echo "start-feature: docs/prd/$slug.md is not on $backlog_ref either" >&2
		exit 6
	fi
fi

# ---------------------------------------------------------------------------
# 5. Keep the branch on top of its base without rewriting history.
if ! git merge-base --is-ancestor "origin/$base" HEAD; then
	echo "start-feature: syncing origin/$base into $branch"
	if ! git merge --no-edit -m "chore: sync $base into $branch" "origin/$base"; then
		git merge --abort
		echo "start-feature: origin/$base conflicts with $branch" >&2
		exit 5
	fi
fi

# ---------------------------------------------------------------------------
# 6. Carry dependencies that the base does not already contain.
while read -r dep dep_branch; do
	[ -n "${dep:-}" ] || continue
	dep_ref=""
	for candidate in "fork/$dep_branch" "origin/$dep_branch"; do
		if git rev-parse --verify --quiet "$candidate" >/dev/null; then
			dep_ref="$candidate"
			break
		fi
	done
	if [ -z "$dep_ref" ]; then
		echo "start-feature: dependency $dep has no fetchable branch $dep_branch" >&2
		exit 4
	fi
	if git merge-base --is-ancestor "$dep_ref" HEAD; then
		echo "start-feature: dependency $dep already present"
		continue
	fi
	echo "start-feature: carrying dependency $dep from $dep_ref"
	if ! git merge --no-edit -m "chore: carry dependency $dep" "$dep_ref"; then
		git merge --abort
		echo "start-feature: dependency $dep conflicts with $branch" >&2
		exit 5
	fi
done <<<"$dep_pairs"

echo "start-feature: ready on $branch (base $base)"
