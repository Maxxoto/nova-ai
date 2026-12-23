# R5 evidence — a refused retake clears the panel's stale capture

- **PRD:** `docs/prd/honour-the-default-scope.md`
- **Surface:** shell + ui
- **Issue:** QA bug #258 (`bug(honour-the-default-scope): refused capture keeps previous capture context in panel`)
- **Date:** 2026-12-24
- **Commit under test:** working tree on `fix/refused-capture-clears-panel-context`

## Change

When `unboxed_ask` finds a refused retake it already drops the stale capture in the shell
(`drop_stale_capture`); the panel was never told, so it kept drawing the previous ask's
context row and citation chip. The shell now emits `panel:capture_cleared` when an unboxed
ask carries no capture and no capture is held (`ask::panel_capture_cleared`); `App.tsx`
listens for it and clears `liveCapture`, `liveRefs`, `liveContextRow` and the skipped note.
A capture the person held is not cleared by the event.

## Gate

```bash
$ cd shell/src-tauri && cargo test --lib ask::tests::a_refused_retake_clears_the_panel_capture
running 1 test
test ask::tests::a_refused_retake_clears_the_panel_capture ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 411 filtered out; finished in 0.03s

$ pnpm --dir shell/ui exec playwright test tests/refused-capture-clears-context.spec.ts e2e/paused.spec.ts
  5 passed (5.3s)

$ bash ~/.orca/automations/nova-ai-loop/gate.sh
GATE: PASS
```

The UI test fails before the change (`Expected: 0, Received: 1` context row) and the Rust
test fails when the `panel:capture_cleared` emission is removed. Verdict: PASS — the unscoped
answer carries no stale context row or citation chip, and a held capture is preserved.

## Review follow-up — 2026-12-24

- `panel_capture_event` now derives the four panel signals (`Skipped`, `Captured`,
  `Cleared`, `Nothing`) from the ask plan, so `lib.rs`'s emission match is exercised by
  `ask::tests::a_refused_retake_clears_the_panel_capture` and
  `ask::tests::a_paused_ask_keeps_its_words_and_loses_the_picture` instead of pinned by
  `include_str!`. Both tests passed.
- The paused path (`panel:capture_skipped`) is now covered in
  `shell/ui/tests/refused-capture-clears-context.spec.ts`: a held previous capture's context
  row and citation chip are cleared and the reason line reads `no capture — captures are paused`.
  The six specs in `tests/refused-capture-clears-context.spec.ts` and `e2e/paused.spec.ts`
  passed.
- `waitForPanelListeners` now waits for `panel:capture_cleared` and `panel:capture_skipped`
  as well, so listener registration order cannot flake the spec.
- Gate rerun: `bash ~/.orca/automations/nova-ai-loop/gate.sh` printed `GATE: PASS`
  (159 passed, rust: 410 passed).
