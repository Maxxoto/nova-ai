# PR #129 — the review's findings, answered

- **PRD:** `docs/prd/bring-the-brain-back.md`
- **RFC:** `docs/rfc/RFC-0016-bring-the-brain-back.md` (§5)
- **Pull request:** [#129](https://github.com/Maxxoto/nova-ai/pull/129), review by
  `nova-ruoxi` at 2026-12-11 12:21 UTC on `b10fed6` — `APPROVE ✅ LGTM` with ten
  non-blocking findings.
- **Surface:** `shell` (the announcement) and `ui` (the banner and its actions)

This file is the proof for a review answer, not for a PRD requirement: no box moved, and
nothing here is a new capability. Three of the findings were behaviour that could ship
wrong and still pass every gate; two of them were questions or notes that needed an
answer instead of a change.

## What changed

- `shell/src-tauri/src/supervisor.rs`: `announcement_event(announcement) -> (&'static str,
  Value)` — the event name and payload the window hears, split from the `emit` in the
  `tauri::AppHandle` impl so a test can pin the strings `App.tsx` subscribes to.
  Finding 1: without it, a rename inside the emit passed every gate and shipped a banner
  nobody showed, because the Rust test collected through `Heard` (the enum) and the
  Playwright specs stubbed the event name by hand.
- `shell/src-tauri/src/supervisor.rs`: `supervisor::tests::the_announcement_names_the_events_the_panel_listens_for`
  asserts `("panel:ready", {})` and `("panel:resting", {"phase": "restarting" | "stopped"})`.
- `shell/ui/src/App.tsx`: `isLinkRefusal` compares the refusal exactly instead of by
  substring (finding 7). Only `BrainLink::send`'s own `"brain offline"` is the link's
  refusal (`shell/src-tauri/src/brain.rs:53,61,73,123`); prose that merely contains the
  words is some other failure and must keep the error banner it belongs to.
- `shell/ui/src/App.tsx`: `retryAsk` sends `brain_restart` only in the `stopped` phase
  (finding 4). While a retry is still scheduled the shell answers
  `Err("brain is running")` and the invoke was dropped, so the click was a silent no-op;
  the resting banner above already says the core is coming back.
- `shell/ui/src/components/panel/AnswerStream.tsx`,
  `shell/ui/src/components/panel/ResultPanel.tsx` and
  `shell/ui/src/components/panel/PanelBanner.tsx`: the `degraded`/spent-budget banner gets
  the restart handler, and `live` additionally requires that handler (finding 5). A
  control that looks live and does nothing was reachable from the design gallery's
  `?state=degraded` panel, where `AnswerStream` passed no `onAction` and `live` was true
  for `stopped`.

Answered without a change:

- Finding 2 (question): `invokeTauri` attaches the catch — `shell/ui/src/tauri.ts:17-23`
  is `invoke(cmd, args).catch(() => undefined)`, so a refused click is swallowed and can
  never be an unhandled rejection. `invokeTauriAsync` is the promise-returning guard and
  every caller of it attaches its own handler.
- Finding 3 (mount-time status read): accepted as a real gap and deliberately not in this
  commit — it needs a new command on the shell and its own e2e, and it is recorded in
  `~/.orca/automations/nova-ai-loop/NEEDS-INPUT.md` rather than half-built here.
- Finding 6: `onRestartBrain` is shared with the browser harness on purpose — the R2 gate
  (`e2e/resting.spec.ts`) reads the click at the shell's own invoke boundary, which is the
  harness's only way to see it, and `invokeTauri` is a no-op outside Tauri, so nothing
  invokes into a shell that is not there.
- Findings 8 and 9 are notes; 10 and 11 are praise. No change.

## Red, then green

Finding 1 — the assertion is new, so it does not compile without the function it pins:

```
$ cd shell/src-tauri && cargo test --lib supervisor::tests::the_announcement_names_the_events_the_panel_listens_for
error[E0425]: cannot find function `announcement_event` in this scope
   --> src/supervisor.rs:986:13
error[E0425]: cannot find function `announcement_event` in this scope
   --> src/supervisor.rs:990:13
error[E0425]: cannot find function `announcement_event` in this scope
   --> src/supervisor.rs:994:13
error: could not compile `nova-shell` (lib test) due to 3 previous errors; 3 warnings emitted
```

Findings 4, 5 and 7 — three new e2e tests, run against the head before the fix:

```
$ cd shell/ui && pnpm exec playwright test e2e/resting-ask.spec.ts e2e/resting.spec.ts
    > 168 |   expect(await shellCalls(page)).not.toContain("brain_restart");
          |                                      ^
    at .../e2e/resting-ask.spec.ts:168:38
  [a Retry while a restart is already scheduled sends nothing]

    Error: expect(locator).toHaveAttribute(expected) failed
    Locator:  locator('.panel-surface')
    Expected: "thinking"
    Received: "complete"
    at .../e2e/resting-ask.spec.ts:199:25
  [an error that only contains the refusal keeps the model's banner]

    Error: expect(received).toContain(expected) // indexOf
    Expected value: "brain_restart"
    Received array: []
    at .../e2e/resting.spec.ts:105:41
  [the spent-budget panel's own banner asks the shell for a restart]

  3 failed
    [chromium] › e2e/resting-ask.spec.ts:148:1 › a Retry while a restart is already scheduled sends nothing
    [chromium] › e2e/resting-ask.spec.ts:172:1 › an error that only contains the refusal keeps the model's banner
    [chromium] › e2e/resting.spec.ts:80:1 › the spent-budget panel's own banner asks the shell for a restart
  3 passed (9.6s)
```

The three that passed are the ones this branch already had, so the red is the new
assertions and not a broken harness. With the fixes in:

```
$ cd shell/ui && pnpm exec playwright test e2e/resting-ask.spec.ts e2e/resting.spec.ts
[WebServer] $ tsc --noEmit && vite build
[WebServer] $ vite preview --port 4173

Running 6 tests using 5 workers

  ✓  1 [chromium] › e2e/resting.spec.ts:22:1 › the coming-back phase keeps the answer and holds the action disabled (206ms)
  ✓  3 [chromium] › e2e/resting-ask.spec.ts:148:1 › a Retry while a restart is already scheduled sends nothing (512ms)
  ✓  4 [chromium] › e2e/resting.spec.ts:49:1 › the stopped phase says so and its action asks the shell for a restart (496ms)
  ✓  2 [chromium] › e2e/resting-ask.spec.ts:172:1 › an error that only contains the refusal keeps the model's banner (547ms)
  ✓  5 [chromium] › e2e/resting-ask.spec.ts:105:1 › a refused ask rests the panel, and Retry asks for a restart (524ms)
  ✓  6 [chromium] › e2e/resting.spec.ts:80:1 › the spent-budget panel's own banner asks the shell for a restart (382ms)

  6 passed (4.4s)
```

`tsc --noEmit` runs inside that `webServer` build, so the changed props type-check before
a single test executes.

## Repository gate

```
$ bash ~/.orca/automations/nova-ai-loop/gate.sh
119 passed, 10 warnings in 25.61s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 310 passed
GATE: PASS
```

`rust: 310 passed` is one more than the 309 on this branch's head: the announcement test.

## What this does not prove

- The e2e harness stands in for the shell: the event names it emits are the ones the
  Rust test now pins, but nothing runs the two together, so the pairing is still two tests
  agreeing on a string rather than one test watching a real emit cross into the webview.
- Finding 3 is not covered: a panel that mounts after `stopped` was announced still shows
  no banner until an ask is refused. That needs a mount-time status read on the shell and
  is not in this commit.
- The `shell/ui/node_modules` directory is tracked in git as a skeleton — 3,543 paths, no
  package payloads (no `typescript/lib`, no `vite/dist`) — so a fresh worktree cannot run
  this spec until `rm -rf shell/ui/node_modules && pnpm install`. That is a pre-existing
  defect of the repository, not of this branch, and it is filed for its own `fix/`.
