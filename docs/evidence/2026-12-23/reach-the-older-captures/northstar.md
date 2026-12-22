# Northstar — reach-the-older-captures

- **Metric:** Count of the feature's seven reach guarantees that hold (see the PRD's
  `## Northstar` section).
- **Target:** 7
- **Measured:** 7 — 2026-12-23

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

At target, the timeline's paging path was audited for dead controls and friction. On a store
whose first page is exactly full — 1000 rows, all of them loaded — `exhausted` stayed false
because the page was not shorter than `LOAD_LIMIT`. The count line correctly said "Counts
cover every one of your 1000 captures.", yet the end of the list still offered a "Load older
captures" control that could only ask for page two and receive nothing. The stats-card
control had the mirror gap: it was offered whenever `remaining > 0`, even if `exhausted` was
already true, and `loadOlder` silently refused.

Fixed in `shell/ui/src/components/timeline/TimelineView.tsx`: paging controls now follow both
the store count (`stats.count > rows.length`) and the `exhausted` flag, so a full page that is
the whole store offers no control and the stats control is hidden once exhausted. The
regression test `does not offer a load control when one full page is the whole store` in
`shell/ui/e2e/timeline.spec.ts` failed before the change (`Expected: 0, Received: 1`) and
passes after it:

```text
$ cd shell/ui && pnpm exec playwright test e2e/timeline.spec.ts
Running 6 tests using 5 workers

  ✓  1 [chromium] › e2e/timeline.spec.ts:169:1 › caps the count-row control at one page when more than a page is left (350ms)
  ✓  3 [chromium] › e2e/timeline.spec.ts:146:1 › says how many are left and loads them without walking the list (373ms)
  ✓  2 [chromium] › e2e/timeline.spec.ts:204:1 › keeps the older control usable when a page cannot be read (368ms)
  ✓  6 [chromium] › e2e/timeline.spec.ts:218:1 › keeps the count line honest after deleting a capture in the viewer (333ms)
  ✓  4 [chromium] › e2e/timeline.spec.ts:189:1 › does not offer a load control when one full page is the whole store (1.1s)
  ✓  5 [chromium] › e2e/timeline.spec.ts:116:1 › loads the next page of captures older than the newest page (1.2s)

  6 passed (5.2s)
```

Repository gate on the same tree:

```text
140 passed, 10 warnings in 29.45s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 372 passed
GATE: PASS
```

## Verdict

PASS — measured `7` against target `7` on 2026-12-23, and the dead end-of-list load control
on an exact-full-page store was removed test-first.
