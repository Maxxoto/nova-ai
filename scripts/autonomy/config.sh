#!/usr/bin/env bash
# Print one value from docs/autonomy/config.env without sourcing it.
#
#   config.sh FEATURE_BASE
read_config() {
	local file
	file="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)/docs/autonomy/config.env"
	sed -n "s/^$1=//p" "$file" 2>/dev/null | tail -n1
}

# git_for_upstream <git args...>
#
# Runs git with the upstream repository's HTTPS prefix protected from the global
# `url.git@github.com:.insteadOf https://github.com/` rewrite. Without this,
# every push URL is rewritten to SSH and issued with the work-account key; with
# it, the URL stays https and the gh credential helper answers with the active
# account. Git applies the longest insteadOf prefix, so an identity mapping for
# https://github.com/<upstream-owner>/ wins over the global rewrite.
git_for_upstream() {
	local repo owner prefix
	repo="$(read_config UPSTREAM_REPO)"
	owner="${repo%%/*}"
	prefix="https://github.com/${owner}/"
	command git -c "url.${prefix}.insteadOf=${prefix}" "$@"
}
