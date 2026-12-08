#!/usr/bin/env bash
# Print one value from docs/autonomy/config.env without sourcing it.
#
#   config.sh FEATURE_BASE
read_config() {
	local file
	file="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)/docs/autonomy/config.env"
	sed -n "s/^$1=//p" "$file" 2>/dev/null | tail -n1
}

# git_for_fork <git args...>
#
# Runs git with the fork's HTTPS prefix protected from the global
# `url.git@github.com:.insteadOf https://github.com/` rewrite. Without this,
# every fork URL is pushed over SSH with the work-account key; with it, the URL
# stays https and the gh credential helper answers with the active account.
# Git applies the longest insteadOf prefix, so an identity mapping for
# https://github.com/<fork-owner>/ wins over the global rewrite.
git_for_fork() {
	local repo owner prefix
	repo="$(read_config FORK_REPO)"
	owner="${repo%%/*}"
	prefix="https://github.com/${owner}/"
	command git -c "url.${prefix}.insteadOf=${prefix}" "$@"
}
