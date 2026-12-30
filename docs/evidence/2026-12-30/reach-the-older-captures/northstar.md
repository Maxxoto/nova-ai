# Northstar — reach-the-older-captures

- **Metric:** Count of the feature's seven reach guarantees that hold (see the PRD's
  `## Northstar` section).
- **Target:** 7
- **Measured:** 7 — 2026-12-30

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; if out=$(cd shell/src-tauri && cargo test --lib --quiet timeline::tests::the_query_carries_the_offset_it_was_asked_for 2>&1) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'northstar leg failed: the query carries the offset it was asked for\n' >&2; fi; if out=$(cd shell/src-tauri && cargo test --lib --quiet capture_store::tests::paging_over_one_timestamp_is_stable_and_never_skips_a_row 2>&1) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'northstar leg failed: the filter offset pages the store without skipping\n' >&2; fi; ui=$(NO_COLOR=1 pnpm --dir shell/ui exec playwright test e2e/timeline.spec.ts 2>&1); ui_status=$?; if [ "$ui_status" -eq 0 ] && printf '%s\n' "$ui" | grep -q '✓.*loads the next page of captures older than the newest page'; then n=$((n+1)); else printf 'northstar leg failed: the window asks for the next page at the loaded offset\n' >&2; fi; if printf '%s\n' "$ui" | grep -q '✓.*does not offer a load control when one full page is the whole store' && printf '%s\n' "$ui" | grep -q '✓.*loads the next page of captures older than the newest page'; then n=$((n+1)); else printf 'northstar leg failed: a short page ends the list\n' >&2; fi; if printf '%s\n' "$ui" | grep -q '✓.*says how many are left and loads them without walking the list' && printf '%s\n' "$ui" | grep -q '✓.*ignores an older page that lands after the store was cleared'; then n=$((n+1)); else printf 'northstar leg failed: the count line names what is left and the press reveals it\n' >&2; fi; if printf '%s\n' "$ui" | grep -q '✓.*caps the count-row control at one page when more than a page is left' && printf '%s\n' "$ui" | grep -q '✓.*keeps the older control usable when a page cannot be read'; then n=$((n+1)); else printf 'northstar leg failed: the paging controls stay usable\n' >&2; fi; if test -s docs/evidence/2026-12-10/reach-the-older-captures/ui-timeline.png; then n=$((n+1)); else printf 'northstar leg failed: the shipped screenshot is missing\n' >&2; fi; echo "$n"; test "$n" -eq 7
```

## Output

```text
7
```

Exit status `0`.

## User-visible refinement

At target, the timeline's paging path was audited for dead controls and friction. With a
text filter active, the stats card kept comparing the filtered rows against the whole
store: a filter matching 1005 of 2010 rows showed "Counts cover the newest 1000 of 2010
captures — 1010 older captures are still on disk." and a count-row control labelled "Load
1000 older captures (next page)", although 1010 was the unfiltered remainder and the
control would page matches, not store rows. A short filtered page (say 1 of 1005 matches)
claimed 1004 older captures were still on disk with no control able to reach them.

Fixed in `shell/ui/src/components/timeline/TimelineView.tsx`: when a text filter is active
the count line names the loaded matches ("Counts cover the newest 1000 captures matching
this filter." / "Counts cover every capture matching this filter — 1005 in total."), and
the count-row control pages matches only while a full filtered page leaves more possible,
labelled "Load 1000 older matches (next page)". The unfiltered count line and labels are
unchanged. The regression test `pages filtered matches without counting them against the
whole store` in `shell/ui/e2e/timeline.spec.ts` failed before the change:

```text
  1) [chromium] › e2e/timeline.spec.ts:299:1 › pages filtered matches without counting them against the whole store
    Error: expect(locator).toBeVisible() failed
    Locator: getByText('Counts cover the newest 1000 captures matching this filter.')
    Error: element(s) not found
  1 failed
```

and passes after it:

```text
  ✓  2 [chromium] › e2e/timeline.spec.ts:235:1 › keeps the older control usable when a page cannot be read (738ms)
  ✓  4 [chromium] › e2e/timeline.spec.ts:172:1 › says how many are left and loads them without walking the list (776ms)
  ✓  3 [chromium] › e2e/timeline.spec.ts:200:1 › caps the count-row control at one page when more than a page is left (1.1s)
  ✓  6 [chromium] › e2e/timeline.spec.ts:249:1 › ignores an older page that lands after the store was cleared (430ms)
  ✓  7 [chromium] › e2e/timeline.spec.ts:275:1 › keeps the count line honest after deleting a capture in the viewer (629ms)
  ✓  8 [chromium] › e2e/timeline.spec.ts:299:1 › pages filtered matches without counting them against the whole store (530ms)
  ✓  5 [chromium] › e2e/timeline.spec.ts:220:1 › does not offer a load control when one full page is the whole store (1.7s)
  ✓  1 [chromium] › e2e/timeline.spec.ts:142:1 › loads the next page of captures older than the newest page (1.8s)
  8 passed (5.7s)
```

Repository gate on the same tree:

```text
176 passed, 10 warnings in 39.19s
ALL CHECKS PASSED
rust: 461 passed
GATE: PASS
```

## Verdict

PASS — measured `7` against target `7` on 2026-12-30, and the filtered-paging count line and
control no longer count filtered matches against the whole store.
