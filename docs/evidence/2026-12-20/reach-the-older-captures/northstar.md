# Northstar — reach-the-older-captures

- **Metric:** Count of the feature's seven reach guarantees that hold (see the PRD's
  `## Northstar` section).
- **Target:** 7
- **Measured:** 7 — 2026-12-20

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

## User-visible refinement

At target, the timeline's paging path was audited for dead controls and friction. Deleting a
loaded capture from the viewer updated the row list but not `capture_store_stats`, so the
count line kept the old total. With every row loaded that left a "Load 1 older capture"
control that could never act (`exhausted` was already true) and a false "1 older capture is
still on disk" claim.

Fixed in `shell/ui/src/components/timeline/TimelineView.tsx`: deleting from the viewer now
decrements the loaded-store count and refreshes `capture_store_stats`. The regression test
`keeps the count line honest after deleting a capture in the viewer` in
`shell/ui/e2e/timeline.spec.ts` failed before the change and passes after it:

```text
$ pnpm --dir shell/ui exec playwright test e2e/timeline.spec.ts --reporter=list
5 passed (5.0s)
```

Repository gate on the same tree:

```text
130 passed, 10 warnings in 23.20s
ALL CHECKS PASSED
rust: 354 passed
GATE: PASS
```

## Verdict

PASS — measured `7` against target `7` on 2026-12-20, and one dead control in the count line
was removed test-first.
