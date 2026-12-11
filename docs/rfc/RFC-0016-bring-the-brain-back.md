# RFC-0016 — A brain that is down says so, and one control brings it back

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-0002](RFC-0002-platform-shell.md) (Platform Shell & Lifecycle) — this RFC
  **amends** its §4.7 give-up arm (`RFC-0002:149-156`) and its §5 `PanelState` interface
  (`RFC-0002:187`)
- **Relates to:** [RFC-0011](RFC-0011-memory-surface-and-input.md) (the panel and its state
  machine) · [RFC-0009](RFC-0009-privacy-offline.md) (unaffected: nothing leaves the Mac,
  nothing is captured, and the offline kill-switch is a different flag)
- **Covers (PRD):** [`docs/prd/bring-the-brain-back.md`](../prd/bring-the-brain-back.md)
- **Measured on:** macOS 26.0.1 (25A362), Apple M4 — this tree at `origin/stage`,
  `cargo test --lib` for the shell and the `shell/ui` Playwright harness for the window
- **Milestone:** post-M3 — a repair to a promise the app already makes, ahead of every
  cosmetic item (§10)

---

## 1. Summary

The design names a state for "the assistant core gave up", and no code produces it. DESIGN.md
pairs `degraded` with "sidecar restart exceeded max (RFC-0002 §4.7)" (`DESIGN.md:463`), the
panel already renders that state (`shell/ui/src/components/panel/AnswerStream.tsx:102`), and
the shell never enters it:

```
$ grep -rn "degraded" shell/src-tauri/src/
shell/src-tauri/src/supervisor.rs:2://! exponential-backoff restart, give up into a degraded tray state.
```

One doc comment and no code. The supervisor writes a tooltip and stops —
`set_tooltip(&app, "Ruoxi — resting (brain offline — restart app)")`
(`shell/src-tauri/src/supervisor.rs:38`) — and the tooltip is the channel the capture flow
overwrites in the middle of the same click (the finding recorded for the tray's trim report:
`docs/prd/notice-the-trim-in-the-tray.md:110`, `:166`). The panel's one resting banner ships a
`Restart` button whose handler is never passed (`AnswerStream.tsx:102` passes no `onAction`,
`PanelBanner.tsx:87` reads `props.onAction`), and a failed ask lands as a *model* error
(`PanelBanner.tsx:61`, "Couldn’t reach the model") or as nothing at all
(`shell/src-tauri/src/lib.rs:596` discards the `send` result; `ask.rs:534` only logs).

**The decision:** the shell treats the brain link as a state it announces — `resting` with the
phase `restarting` while it still means to retry, `stopped` once the budget is spent, and
`ready` when a sidecar is running again — the panel shows that state as a banner with an
action, and the action is a `brain_restart` command that supervises again with a fresh budget
instead of asking the person to relaunch the app.

## 2. Motivation

- **A person who presses Retry gets a dead panel.** `onRetry` sets `thinking` and then invokes
  `session_ask`, whose promise it swallows: `setLiveState("thinking")` at `App.tsx:644`,
  `invokeTauriAsync("session_ask", …)?.catch(() => undefined)` at `:645-648`. When the link is
  down, `BrainLink::send` returns `Err("brain offline")` before queueing anything
  (`shell/src-tauri/src/brain.rs:52-58`), so the orbit animation runs forever over an answer
  that was never asked for.
- **A voice ask is dropped in silence.** The hands-free path ends
  `let _ = brain.send("session.ask", params);` (`lib.rs:596`) and the push-to-talk path logs
  `ruoxi: ask send failed` and tells the panel nothing (`ask.rs:533-535`). The person sees their
  transcript and then nothing, twice.
- **The app blames the model for its own dead process.** Every failure with a captured question
  becomes `panel:error`, whose banner reads "Couldn’t reach the model. Your capture is safe
  locally." (`PanelBanner.tsx:60-62`). The person checks a key, a quota, a network; the actual
  cause is a child process that is not running.
- **The design's restoring state is unreachable, and its control is dead.** The banner prints
  "Ruoxi is resting — the assistant core is restarting" (`PanelBanner.tsx:83`) whenever it
  renders, but nothing renders it in the app (`grep -rn "degraded" shell/src-tauri/src/` is one
  comment; the only `setLiveState` calls are the five event listeners at `App.tsx:422-475`), and
  its Restart button calls `undefined`. A design contract that says a banner is "always with an
  action" (`DESIGN.md:520-521`) is met by a button that does nothing.
- **There is no way back that a person can find.** After five generations
  (`MAX_RESTARTS` at `supervisor.rs:28`) `run` writes the tooltip and returns
  (`:37-45`), so the pump that owns the request receiver is gone: saving Settings afterwards
  only bumps `BRAIN_EPOCH` (`:51-53`) for a loop that no longer exists, and the tray has eleven
  items (`tray.rs:368-431`) none of which touches the brain. The only recovery is quitting and
  reopening the app, which the tooltip says in a channel nobody is looking at.
- **Who pays.** The person mid-question, who is told the wrong cause and given a control that
  does nothing; and the next reviewer, who reads `DESIGN.md:463` and finds the state missing.

## 3. Scope

### In

1. A link state the shell announces: `panel:resting {phase}` (`"restarting"` / `"stopped"`) when
   the sidecar leaves and the budget is spent, `panel:ready` when a sidecar has spawned.
2. The phase decided by a pure function of the restart counter, so both phases are a unit test
   and not a side effect of timing.
3. A `brain_restart` command that supervises again with a fresh budget, accepted only while the
   supervisor is `stopped`; the give-up arm waits for that signal instead of returning.
4. The panel's resting banner: both phases in their own words, the action live only when a
   restart can act, and the banner shown above the answer rather than in place of it.
5. A refused ask leaves `thinking` into the resting banner, and Retry while resting asks for a
   restart instead of queueing into a dead link.
6. The evidence image, captured from the shipping UI through the panel's dev-QA state.

### Out

- **The restart schedule.** `MAX_RESTARTS`, the backoff and the ping interval stay RFC-0002
  §4.7's (`supervisor.rs:28-45`); this RFC adds a way to ask for a new budget, not a new policy
  for spending one.
- **A tray menu control for the brain.** The tray's menu is a fixed nine-item set plus two
  checks (`DESIGN.md:274-282`); the panel is where a failed ask lands, so the action lives
  there. A tray line is its own decision, not a rider on this one.
- **Automatic revive after giving up.** A timer that respawns forever hides a persistent fault
  and keeps a broken child on the CPU; a person's click is the signal that something changed.
- **An OS notification or an alert dialog.** A new dependency and a permission, not a state.
- **Anything on the sidecar's side.** `ping`, `health` and `session.ask` already exist
  (`src/app/interfaces/sidecar/server.py`); the brain never learns that it was restarted.
- **Crash reporting, telemetry, or a log the person reads.** RFC-0009's "nothing leaves" holds.
- **Windows/Linux arm details.** The same events and command; the difference is which process
  the shell spawns, which `supervisor.rs` already owns.

## 4. Detailed Design

### 4.1 What the system does today

| Moment | Today | Evidence |
| --- | --- | --- |
| a sidecar generation dies | pump breaks, `link.set_online(false)`, kill, backoff, spawn again | `supervisor.rs:30-45`, `:144-145` |
| the budget is spent | tooltip `Ruoxi — resting (brain offline — restart app)`, `run` returns | `supervisor.rs:37-45` |
| the panel asks while down | `Err("brain offline")` before the request is queued | `brain.rs:52-58` |
| the shell shows that | typed ask: rejected promise swallowed (`App.tsx:645-648`); voice asks: `let _ =` (`lib.rs:596`) or a log line (`ask.rs:534`) | |
| the panel renders it | a resting banner exists in the design gallery and in `AnswerStream.tsx:102`; no event ever sets that state | `App.tsx:422-475` |
| its action | `Restart` button with `onClick={props.onAction}`, and `AnswerStream.tsx:102` passes none | `PanelBanner.tsx:84-91` |
| the words the design prescribes | "exceeded max" state, banner "always with an action" | `DESIGN.md:463`, `:520-521` |

The state the design describes and the state the app can reach are two different lists, and
the gap is one event:

```
$ grep -rn '"panel:resting"\|"panel:ready"\|fn brain_restart' shell/src-tauri/src shell/ui/src | wc -l
       0
$ grep -n "setLiveState(" shell/ui/src/App.tsx
422:          setLiveState("transcribing");
439:          setLiveState("ask");
447:          setLiveState("listening");
460:          setLiveState("ask");
466:          setLiveState("streaming");
472:          setLiveState("complete");
475:      track(await listenTauri<ErrorPayload>("panel:error", () => setLiveState("error")));
644:                  setLiveState("thinking");
```

The supervisor's own give-up is a `return`, so the receiver it took (`let mut requests =
link.take_receiver()`, `:32`) dies with it. Nothing in the process can start a generation again:
`request_brain_restart` only bumps an atomic (`:51-53`) that the pump loop watches while it is
running (`:109-118`), and the only callers are the settings listener (`lib.rs:331-334`) and the
late keychain answer (`llm.rs:47-49`).

### 4.2 The decision

**The brain link is an announced state — `restarting`, `stopped`, `ready` — the panel shows it
as a banner with an action, and the action restarts supervision with a fresh budget.**

The options that lost:

| Option | Cost | Why rejected |
| --- | --- | --- |
| Keep the tooltip and let the error banner stand | zero code | The tooltip is overwritten by the next capture (`lib.rs:464`, `:217` — the same channel the trim PRD had to route around), and "Couldn’t reach the model" is a lie about the app's own process |
| Send the ask again when Retry is pressed | one UI change | `BrainLink::send` refuses while the link is down (`brain.rs:52-58`), so a retry into a dead link reproduces the same failure with more animation |
| Lift the restart cap and retry forever | delete one line | A persistent spawn failure loops child processes forever; RFC-0002 §4.7 fixed max N for exactly that (`RFC-0002:153`, risk row `:200`), and the decision is not this RFC's to overturn |
| Relaunch the app from the banner | one `process::restart` | Throws away the panel's thread, the open windows and the tray state for a child process the app owns; `remember-the-panel-conversation` exists because a *brain* restart is the supported recovery, not a relaunch |
| A tray item instead of a panel banner | one menu row | The failed ask lands in the panel; the tray menu's contents are fixed by `DESIGN.md:274-282`, and the panel is where the person already is |
| Announce only `resting`, with no phase | one fewer event field | "Restarting" is false once the budget is spent — the wording would lie in exactly the case the design exists for; the phase is a `u32` comparison and one test |
| **One event with a phase, one command, a fresh budget on request** | one event pair, one command, one signal, one banner | — (chosen) |

The counting stays where it is: `run` keeps `restarts` and the backoff, and gains one arm — when
`restarts > MAX_RESTARTS` it announces `stopped` and waits for a revive signal instead of
returning. A revive resets `restarts` to `0` and loops, so a person's click, not a timer, is what
starts spending budget again.

The link state is deliberately *not* the panel's own state machine: the panel's answer, its
transcript and its controls stay on screen while the core is down. This is why the banner goes in
the banner slot above the answer rather than replacing the answer area, which is where
`AnswerStream.tsx:102` puts the gallery's version of it.

### 4.3 Measurement protocol

Every run is on this Mac, from this tree at `origin/stage`, release or dev profile does not
matter (nothing here is timing-sensitive), with the real sidecar spawned from `python3 -m
app.interfaces.sidecar` and killed by hand.

| # | What it settles | Command / action | Pass looks like |
| --- | --- | --- | --- |
| 1 | both phases are a function of the counter, not of timing | `cargo test --lib supervisor::tests::` | the two new tests pass; the existing four still pass |
| 2 | the banner renders both phases from the event, and its action calls the shell | `cd shell/ui && pnpm exec playwright test e2e/` | the resting and refused-ask specs pass beside the existing timeline/motion specs |
| 3 | a dead sidecar rests the panel without a relaunch | start the app, then `pkill -9 -f app.interfaces.sidecar`, five times, one per backoff | the panel shows "coming back" between attempts and "not running" after the fifth; the tray tooltip agrees; no relaunch |
| 4 | one click brings a working brain back | press **Restart** in that banner | the banner leaves within one ping interval (5 s default, `settings.rs:32-34`), the tooltip returns to "brain connected", a typed ask answers |
| 5 | a refused ask does not hang the panel | with the brain down, press **Retry** on the last answer | the orbit stops and the resting banner explains it; the panel never stays in `thinking` |
| 6 | the endpoints in §5 are reachable | `cargo test --lib` (whole crate) plus the `shell/ui` build (`tsc --noEmit`) | green, and the gate prints `GATE: PASS` |

Run 4 is the gate: if a revived generation does not answer a ping, the decision ships as
"Restart relaunches the app" instead, and §11 records why — the announcing half (runs 1, 3, 5)
stands either way, because a dead brain that says nothing is the defect this RFC removes.

### 4.4 Packaging

- **Ships:** Rust code in `shell/src-tauri/src/{supervisor,brain,lib}.rs` and the panel in
  `shell/ui/src`. No new crate feature, no new dependency, no bundle content: `tauri` 2 and
  `tokio` (already both used) carry the event and the signal, and Playwright is already a dev
  dependency of `shell/ui` (`package.json`, `@playwright/test` 1.62.1).
- **Not carried:** a second process manager, a supervision crate, or an IPC method the brain
  could read. The sidecar is unchanged, so the bundled brain does not have to be rebuilt.
- **Test surface:** the phase function is free of `tauri::AppHandle`, so `cargo test --lib` runs
  it; the UI half runs in the existing `vite preview` build the other e2e specs use.

### 4.5 Rollback

1. `git revert` of the two commits returns the supervisor to `return`-on-give-up and the panel
   to the error banner; nothing else in the tree reads the new events, so no other surface has
   to follow.
2. There is no settings key, no on-disk state and no wire change: the link state lives in one
   process and dies with it, so a profile written before or after is identical.
3. The design copy for the `stopped` phase moves with the implementation commit; reverting that
   commit restores `DESIGN.md:271`'s single line.

## 5. Interfaces and data structures

| Name | Kind | Where | What |
| --- | --- | --- | --- |
| `RestingPhase` | enum `{Restarting, Stopped}` | `supervisor.rs` | the two phases, with `as_str` → `"restarting"` / `"stopped"` |
| `phase_for(restarts: u32) -> Option<RestingPhase>` | pure fn | `supervisor.rs` | `Some(Restarting)` while a restart is scheduled, `Some(Stopped)` past `MAX_RESTARTS`, `None` once a generation is running; the whole test surface of R1 |
| `panel:resting` | Tauri event, payload `{ "phase": "restarting" \| "stopped" }` | emitted by `supervisor.rs` | the link is down, and whether a retry is still coming |
| `panel:ready` | Tauri event, payload `{}` | emitted by `supervisor.rs` after a successful spawn | a generation is running; clears the banner |
| `ReviveSignal` | `tokio::sync::Notify`, one per process, held beside `BrainLink` | `supervisor.rs`, `lib.rs` | what the give-up arm waits on |
| `brain_restart` | `#[tauri::command] fn brain_restart(state: State<…>) -> Result<(), String>` | `brain.rs` or `lib.rs`, registered with the other commands | `Ok` when the notification was delivered; `Err("brain is running")` while a generation is alive, so a stray click cannot spawn a second sidecar |
| `ruoxi: brain resting (restarting\|stopped)` | log line | `supervisor.rs` | what the state was, once per transition, not per ping |
| `is_online()` | existing method | `brain.rs:47-49` | stays the send-time truth; R4 rests on it and not on a new flag |
| `resting` | panel prop, `{ phase }` or `null` | `shell/ui/src/App.tsx` → `ResultPanel` → `AnswerStream` | what the banner renders; not part of `PanelState`, so the answer stays |
| "coming back" / "not running" | the banner's words | `PanelBanner.tsx`, `DESIGN.md:271` for the first | the copy of the two phases; the `stopped` line is "Ruoxi is resting — the assistant core is not running." and its action reads `Restart` |

`PanelState` in `RFC-0002:187` stays `{hidden, streaming, complete, error}`: the resting state
is the *link's*, and a panel that is `complete` while the core is down is a real state that a
single-valued enum cannot say.

## 6. Risks and failure modes

| Risk | How it shows up | Mitigation |
| --- | --- | --- |
| A revive spawns a second sidecar beside a live one | two brains, doubled answers, two processes writing one workspace | `brain_restart` answers `Err("brain is running")` unless the supervisor is in `Stopped`; the phase is the only thing that flips to `Stopped`, and R1's test pins it |
| The banner replaces the answer a person was reading | the answer vanishes the moment the brain hiccups | the resting banner is a separate prop in the banner slot, above the answer (`§4.2`); R2's spec asserts the answer text is still in the DOM while resting |
| "Restarting" is shown when nothing is restarting | the same lie in new words | two phases from the counter (`phase_for`), with the `Stopped` wording in R2's test |
| A model failure is reported as a dead core | a key or quota problem relabelled "the assistant core is not running" | the banner renders `resting` only from `panel:resting`; `panel:error` keeps its own banner, and R4's spec asserts the model banner is absent when the link refused the ask |
| A revive makes a crash loop immortal | a broken sidecar respawns every few seconds for the app's life | the budget still caps each request at `MAX_RESTARTS` (`supervisor.rs:28`); the reset happens only on a click |
| The state goes stale when the panel is closed during a revive | the panel opens later still saying "not running" | `panel:ready` is emitted on every successful spawn and the panel listens at mount (`App.tsx:422-475`), so what it renders is the last event, not a timer |
| An e2e spec flakes and the gate cannot be trusted | a red branch nobody believes | the specs stub `window.__TAURI_INTERNALS__.invoke` exactly as `e2e/timeline.spec.ts:52-90` does, assert DOM text and the recorded call, and use no timers or network |

## 7. Open questions

1. **Should the tray carry the same action?** Maxxoto, before the PRD's R3 lands. It does not
   block the design (the panel's control is the one a failed ask points at) and §3 records the
   reason it is not in this RFC.
2. **Should a revive happen automatically once, after the give-up, on the next capture?** No —
   an ask that triggers a silent respawn would make the state's first appearance an answer that
   arrived late. Recorded so it is not relitigated.
3. **Does `stopped` need a way to see the last N spawn errors?** Out of scope (§3); the answer
   would be a log surface, and RFC-0009's "nothing leaves" makes it a local file design of its
   own.

## 8. Dependencies

| Dependency | Kind | Version or pin | Why |
| --- | --- | --- | --- |
| `tauri` | crate | `2` (`shell/src-tauri/Cargo.toml:11`) | `Emitter` for the two events, `#[tauri::command]` for the revive |
| `tokio` | crate | the workspace pin (`Cargo.toml`) | `sync::Notify` for the revive signal, `time::sleep` for the existing backoff |
| `@playwright/test` | dev dependency | `1.62.1` (`shell/ui/package.json`) | the two UI specs; already used by `e2e/timeline.spec.ts` and `e2e/motion.spec.ts` |
| [RFC-0002](RFC-0002-platform-shell.md) | RFC | amended by this one | it owns sidecar supervision and the panel's state list |

## 9. Acceptance mapping

The PRD this RFC asks for — `docs/prd/bring-the-brain-back.md`, `surface: shell`,
`visual: true`, `rfc:` this file — carries exactly these five requirements.

| RFC section | Decision | PRD requirement | Gate |
| --- | --- | --- | --- |
| §4.2, §5 `RestingPhase`/`phase_for` | the phase is the counter's function, announced on every transition | `R1` | `cd shell/src-tauri && cargo test --lib supervisor::tests::the_panel_hears_the_brain_leave_and_return` → `1 passed` |
| §4.2, §5 `resting` prop, words | the panel shows both phases above the answer, action live only when stopped | `R2` | `cd shell/ui && pnpm exec playwright test e2e/resting.spec.ts` → `2 passed` |
| §4.2, §5 `brain_restart`, `ReviveSignal` | one command restarts supervision with a fresh budget and no relaunch | `R3` | `cd shell/src-tauri && cargo test --lib supervisor::tests::a_restart_after_giving_up_supervises_again` → `1 passed` |
| §4.2, §5 `is_online()` | a refused ask leaves `thinking` into the banner, and Retry asks for a restart | `R4` | `cd shell/ui && pnpm exec playwright test e2e/resting-ask.spec.ts` → `1 passed` |
| §4.3 run 2 | the change is visible, so a picture of it is the proof | `R5` | `test -s docs/evidence/<date>/bring-the-brain-back/ui-resting-banner.png` → exit 0 |

## 10. Milestone alignment

Post-M3 and ahead of the cosmetic backlog (`ruoxi-in-the-dock` is explicitly last): this
repairs a promise the shipped app makes and then breaks, so it lands before anything that only
adds polish. Inside the change, the order is the phase function and its event first (R1, no UI
needed to review), the revive command second (R3, the only piece that touches process
lifecycle), the banner third (R2), the refused-ask path fourth (R4), and the image last (R5)
because the picture shows all four.

## 11. Changelog

- 2026-12-11 — RFC written: the decision, the seven options that lost, the six runs that measure
  it, and the three questions that are not blocking. No code.
