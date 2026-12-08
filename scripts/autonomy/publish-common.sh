#!/usr/bin/env bash
# Shared tail of every publish: push one branch to the upstream repository and
# open its pull request against the configured base, with the configured
# reviewer.
#
#   publish_branch <branch> <base> <title> <body_file>
#
# Prints the pull-request URL on stdout and every progress line on stderr, so a
# caller can capture the URL on its own stdout. Returns 0 when a pull request
# already exists or was just opened, 3 when the push failed, 5 when GitHub
# refused the pull request.
#
# The caller sources config.sh before this file, sets SCRIPT_DIR, and has
# already switched `gh` to the configured account: both publish.sh and
# publish-prd.sh trap-restore that account themselves.
#
# Contract: docs/autonomy/LOOP.md
set -uo pipefail

# request_review <pr_url>
#
# The loop authors the pull request as nova-ruoxi, and GitHub refuses to add the
# author as its own reviewer. The named reviewer asks on its own behalf for this
# one call and the loop's account is put back.
request_review() {
	local pr_url="$1" reviewer reviewer_account before
	reviewer="$(read_config PR_REVIEWER)"
	reviewer_account="$(read_config REVIEWER_ACCOUNT)"
	[ -n "$reviewer" ] && [ -n "$reviewer_account" ] || return 0
	if before="$(bash "$SCRIPT_DIR/gh-account.sh" as "$reviewer_account")"; then
		if gh pr edit "$pr_url" --add-reviewer "$reviewer" >/dev/null 2>&1; then
			echo "publish: requested review from $reviewer" >&2
		else
			echo "publish: could not request review from $reviewer, add it by hand" >&2
		fi
		bash "$SCRIPT_DIR/gh-account.sh" restore "$before" >/dev/null 2>&1 || true
	fi
	return 0
}

publish_branch() {
	local branch="$1" base="$2" title="$3" body_file="$4"
	local upstream owner existing pr_url

	upstream="$(read_config UPSTREAM_REPO)"
	[ -n "$branch" ] && [ -n "$upstream" ] || {
		echo "publish: branch or UPSTREAM_REPO is missing" >&2
		return 2
	}
	owner="${upstream%%/*}"

	# The branch is pushed to the repository itself: nova-ruoxi is a write
	# collaborator, so there is no fork remote and no cross-repository request.
	if ! git remote get-url upstream >/dev/null 2>&1; then
		git remote add upstream "https://github.com/$upstream.git" || return 3
	fi

	existing="$(gh pr list --repo "$upstream" --head "$owner:$branch" --state open \
		--json url --jq '.[0].url' 2>/dev/null)"
	if [ -n "$existing" ]; then
		echo "publish: pull request already open at $existing" >&2
		printf '%s\n' "$existing"
		return 0
	fi

	echo "publish: pushing $branch to $upstream" >&2
	git_for_upstream fetch --quiet --prune upstream || true
	git_for_upstream push --quiet --force-with-lease upstream "HEAD:refs/heads/$branch" || {
		echo "publish: push of $branch to $upstream failed" >&2
		return 3
	}

	pr_url="$(gh pr create \
		--repo "$upstream" \
		--base "$base" \
		--head "$owner:$branch" \
		--title "$title" \
		--body-file "$body_file")" || {
		echo "publish: gh pr create failed" >&2
		return 5
	}
	echo "publish: opened $pr_url" >&2

	request_review "$pr_url"
	printf '%s\n' "$pr_url"
	return 0
}
