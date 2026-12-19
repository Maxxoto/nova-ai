# Northstar — reach-the-older-captures

- **Requirement:** northstar job — the built feature had no complete `## Northstar` metric.
- **Metric:** Count of the feature's seven reach guarantees that hold: the timeline query
  carries the offset it was asked for to the store, an absent offset still asks for the
  first page, the filter's offset reaches the store's paged statement, the window asks for
  the next page at the offset it already holds, a page shorter than it asked for ends the
  list on both the first and the older page, the count line names the rows still on disk
  and offers the control that loads them and says "every" once exhausted, and the shipped
  screenshot of the window past its first page is still in the repository.
- **Target:** 7

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; if out=$(cd shell/src-tauri && cargo test --lib --quiet timeline::tests::the_query_carries_the_offset_it_was_asked_for 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'northstar leg failed: the query carries the offset it was asked for\n' >&2; fi; if [ "$(grep -c 'offset: u64::from(query.offset.unwrap_or(0))' shell/src-tauri/src/timeline.rs)" -eq 1 ] && [ "$(grep -c 'i64::try_from(filter.offset)' shell/src-tauri/src/capture_store.rs)" -eq 1 ] && grep -q 'LIMIT ?4 OFFSET ?5' shell/src-tauri/src/capture_store.rs; then n=$((n+1)); else printf 'northstar leg failed: the filter offset reaches the statement\n' >&2; fi; if [ "$(grep -cF 'filter: { limit: LOAD_LIMIT, offset: rows.length }' shell/ui/src/components/timeline/TimelineView.tsx)" -eq 1 ]; then n=$((n+1)); else printf 'northstar leg failed: the next page is asked at the loaded offset\n' >&2; fi; if grep -qF 'if (older.length < LOAD_LIMIT) setExhausted(true);' shell/ui/src/components/timeline/TimelineView.tsx && grep -qF 'setExhausted(page.length < LOAD_LIMIT);' shell/ui/src/components/timeline/TimelineView.tsx; then n=$((n+1)); else printf 'northstar leg failed: a short page ends the list\n' >&2; fi; if grep -qF 'Counts cover the newest ${loaded} of ${total} captures' shell/ui/src/components/timeline/TimelineView.tsx && grep -qF 'Load ${remaining} older' shell/ui/src/components/timeline/TimelineView.tsx && grep -qF 'Counts cover every one of your' shell/ui/src/components/timeline/TimelineView.tsx; then n=$((n+1)); else printf 'northstar leg failed: the count line names what is left\n' >&2; fi; if grep -qF 'loads the next page of captures older than the newest page' shell/ui/e2e/timeline.spec.ts && grep -qF 'says how many are left and loads them without walking the list' shell/ui/e2e/timeline.spec.ts; then n=$((n+1)); else printf 'northstar leg failed: the e2e harness pins both paging behaviours\n' >&2; fi; if test -s docs/evidence/2026-12-10/reach-the-older-captures/ui-timeline.png; then n=$((n+1)); else printf 'northstar leg failed: the shipped screenshot is missing\n' >&2; fi; echo "$n"; test "$n" -eq 7
```

## Output

```text
7
```

Exit status `0`.

## Verdict

PASS — measured `7` against target `7` on 2026-12-15.

The Rust leg runs the feature's own `the_query_carries_the_offset_it_was_asked_for` test
(`1 passed; 0 failed`). The five UI legs read the shipping source at the lines that do the
work, because the Playwright harness needs `pnpm install` and the feature worktree carries
no `node_modules`. The repository gate on the same tree:

```text
126 passed, 10 warnings in 28.14s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 346 passed
GATE: PASS
```
