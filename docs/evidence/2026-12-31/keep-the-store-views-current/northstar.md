# Northstar — keep-the-store-views-current

- **Metric:** Count of the three end-to-end guarantees that hold: Settings Memory
  re-reads swept refs on focus, Timeline re-reads rows and store stats on focus
  and filter changes so counts and cards agree, and the committed capture shows
  the agreeing Timeline.
- **Command:** `bash scripts/northstar/keep-the-store-views-current.sh`
- **Target:** 3
- **Measured:** 3 — 2026-12-31

## Output

```
$ bash scripts/northstar/keep-the-store-views-current.sh
3
$ echo $?
0
```

The count equals the target: the Settings focus spec passes (`1 passed`), the
Timeline store-views suite passes (`2 passed`), and the PRD-linked
`docs/evidence/2026-12-24/keep-the-store-views-current/ui-store-views.png` is
non-empty.

## At-target audit and one test-first fix

Audited the feature's user-visible path in `SettingsWindow.tsx`,
`MemorySection.tsx` and `TimelineView.tsx`: the focus listeners and controls
are wired, and the R1/R2 generation guards cover focus and filter passes. Found
one remaining stale-count race in the same path: after deleting a capture from
the Timeline viewer, the follow-up `capture_store_stats` confirmation was
applied without the `generationRef` guard. If a focus or filter refresh started
while that answer was in flight, the older delete count (25) landed last and
overwrote the newer store count (26) beside the 26 cards — the exact mismatch
this feature exists to remove.

Added a Playwright case in `shell/ui/tests/store-views.spec.ts` (outside the
`Timeline store views:` gate namespace, so the recorded `2 passed` R2 gate is
unchanged): `Timeline single-capture delete keeps a newer focus refresh when
its older stats answer lands last`. It failed before the fix:

```
✘ 1 [chromium] › tests/store-views.spec.ts:645:1 › Timeline single-capture delete keeps a newer focus refresh when its older stats answer lands last
Error: expect(locator).toBeVisible() failed
Locator: locator('section').filter({ has: getByRole('heading', { name: 'Store' }) }).getByText('26', { exact: true })
1 failed
```

`TimelineView.tsx` now captures `generationRef.current` before the delete's
`capture_store_stats` request and applies the answer only if no newer refresh
pass has started. The full spec is green:

```
$ pnpm --dir shell/ui exec playwright test tests/store-views.spec.ts
5 passed (4.7s)
```

Repository gate:

```
$ bash ~/.orca/automations/nova-ai-loop/gate.sh
181 passed, 10 warnings in 40.54s
ALL CHECKS PASSED
rust: 443 passed
GATE: PASS
```

- **Verdict:** PASS — all three guarantees hold and the audited stale-count
  race after a single-capture delete is closed by a test that fails without the
  change.
