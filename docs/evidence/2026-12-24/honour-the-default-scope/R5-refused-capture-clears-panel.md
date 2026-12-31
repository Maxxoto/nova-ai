# R5 evidence — a refused retake clears the panel's stale capture

- **PRD:** `docs/prd/honour-the-default-scope.md`
- **Surface:** shell + ui
- **Issue:** QA bug #258 (`bug(honour-the-default-scope): refused capture keeps previous capture context in panel`)
- **Date:** 2026-12-24
- **Commit under test:** `25093635d0195f32189570ae94079546f195061f` (PR #280, already merged on `stage`)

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
