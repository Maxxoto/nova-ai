# Northstar — zoom-a-capture

- **Requirement:** northstar job — the built feature had no complete `## Northstar` metric.
- **Metric:** Count of the feature's six shipped checks that hold: five behavioural guarantees
  — the stored frame is served byte for byte and a path outside the store is refused, the
  viewer opens at fit and steps 1×–8× with a double-click reset, ← and → walk the captures of
  the same day and Esc closes over an unmoved Timeline, the row's metadata is shown with
  Reveal in Finder wired to the confined file, delete goes through the shared typed-DELETE
  guard and closes the viewer — plus the committed visual proof referenced by the PRD.
- **Target:** 6

## Command

Run from the repository root:

```bash
bash scripts/northstar/zoom-a-capture.sh
```

The script executes all three Rust commands (`capture_original_serves_the_stored_bytes_and_refuses_escape`,
`timeline_row_carries_what_the_viewer_shows`, `delete_one_forgets_only_the_named_capture`)
and all four Playwright tests in `shell/ui/tests/zoom.spec.ts` against the production build;
it installs `shell/ui` dependencies offline from the pnpm store when a fresh worktree has no
`node_modules`, and keeps diagnostics in the leg-failure message on stderr.

## Output

```text
6
```

Exit status `0`.

## Verdict

PASS — measured `6` against target `6` on 2026-12-15; re-measured `6` with the reviewed
script on 2026-12-16.

The repository gate on the same tree:

```text
126 passed, 10 warnings in 22.00s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 346 passed
GATE: PASS
```
