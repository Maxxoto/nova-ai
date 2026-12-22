---
feature: bring-the-brain-back
branch: feat/bring-the-brain-back
base: stage
rfc: docs/rfc/RFC-0016-bring-the-brain-back.md
surface: shell
visual: true
order: 210
depends: []
---

# Bring the brain back from the panel

- **Owner:** Maxxoto
- **Status:** Proposed — awaiting review
- **Refs:** `shell/src-tauri/src/supervisor.rs:28` (`MAX_RESTARTS`), `:30-45` (the give-up arm
  and the tooltip), `:144-145` (the generation's end) · `shell/src-tauri/src/brain.rs:47-58`
  (`is_online`, and the refusal a dead link returns) · `shell/src-tauri/src/lib.rs:596` (the
  voice ask's discarded result), `:464`/`:217` (the tooltip the capture flow rewrites) ·
  `shell/src-tauri/src/ask.rs:533-535` (the push-to-talk ask's log line) ·
  `shell/ui/src/App.tsx:422-475` (every state the panel can enter), `:641-649` (Retry) ·
  `shell/ui/src/components/panel/AnswerStream.tsx:102` (the resting banner, with no action) ·
  `shell/ui/src/components/panel/PanelBanner.tsx:60-62`, `:83-91` (the two banners' words and
  the unbound button) · `docs/DESIGN.md:271`, `:463`, `:520-521` (the design's degraded state) ·
  RFC-0002 §4.7 (`:149-156`) and its risk row (`:200`) · RFC-0016 (this PRD's decision)

## 1. Problem

RFC-0002 promised a visible degraded mode and the design described it, and neither has an
emitter in the code:

> - Supervisor in Rust core: spawn Python sidecar at app start (bundled
>   runtime), health-check via periodic `ping`, exponential-backoff restart on
>   crash (max N, then degraded-mode tray notice), graceful SIGTERM-style
>   shutdown on app quit.
> — `docs/rfc/RFC-0002-platform-shell.md:151-154`

> | Sidecar crash loop | Dead assistant | Backoff + degraded mode + user-visible status |
> — `RFC-0002-platform-shell.md:200`

> | **degraded** | sidecar restart exceeded max (RFC-0002 §4.7) | moon-zzz | `{components.banner-degraded}` (tray glyph unchanged — words carry it) |
> — `docs/DESIGN.md:463`

> - **Banners** — `banner-error` / `banner-degraded`: inline, tinted, always with an
>   action; never toast modals.
> — `docs/DESIGN.md:520-521`

The panel can render that state. Nothing can put it there:

```
$ grep -rn "degraded" shell/src-tauri/src/
shell/src-tauri/src/supervisor.rs:2://! exponential-backoff restart, give up into a degraded tray state.
$ grep -rn '"panel:resting"\|"panel:ready"\|fn brain_restart' shell/src-tauri/src shell/ui/src | wc -l
       0
```

One doc comment, no event, no command. The supervisor's give-up is this and only this:

```
$ sed -n '30,45p' shell/src-tauri/src/supervisor.rs
pub async fn run(app: tauri::AppHandle, link: BrainLink) {
    let mut restarts: u32 = 0;
    // Taken once so queued requests survive sidecar respawns.
    let mut requests = link.take_receiver();
    loop {
        supervise_once(&app, &link, &mut requests).await;
        restarts += 1;
        if restarts > MAX_RESTARTS {
            set_tooltip(&app, "Ruoxi — resting (brain offline — restart app)");
            return;
        }
        let backoff_secs = 1u64 << (restarts - 1).min(5);
        sleep(Duration::from_secs(backoff_secs)).await;
    }
}
```

`return` ends the only task that holds the request receiver, so nothing in the running app can
start a generation again: the settings listener bumps an atomic (`supervisor.rs:51-53`) that the
pump watches while it is alive (`:109-118`), and the tray's eleven items touch captures,
meetings, Settings and Quit (`tray.rs:368-431`) but never the brain. The one message is a
tooltip, and the tooltip is the channel the capture flow overwrites in the same breath — the
finding already recorded for the tray's trim report (`docs/prd/notice-the-trim-in-the-tray.md:110`).

So a person with a dead core gets one of three things, and none of them is the truth:

1. **A panel stuck thinking.** Retry sets the state and swallows the refusal:

```
$ sed -n '641,649p' shell/ui/src/App.tsx
          onRetry={
            isTauri
              ? () => {
                  setLiveState("thinking");
                  invokeTauriAsync("session_ask", {
                    transcript: lastSpokenQuestionRef.current || "what is this?",
                    captureIds: liveCapture ? [liveCapture.id] : [],
                  })?.catch(() => undefined);
                }
```

`BrainLink::send` returns `Err("brain offline")` before queueing anything
(`brain.rs:52-58`), so the promise rejects, the catch discards it, and the orbit runs over an
answer nobody asked for.

2. **A dropped question.** The voice path ends `let _ = brain.send("session.ask", params);`
   (`lib.rs:596`) and the push-to-talk path keeps its `Result` to one log line
   (`ask.rs:533-535`). The transcript appears and then nothing else does.

3. **A wrong cause.** Any failure with a capture on screen becomes `panel:error`, whose banner
   reads "Couldn’t reach the model. Your capture is safe locally."
   (`PanelBanner.tsx:60-62`). The person audits a key, a quota, a network — never the child
   process the app owns.

And the control the design put there does nothing:

```
$ sed -n '83,91p' shell/ui/src/components/panel/PanelBanner.tsx
        Ruoxi is resting — the assistant core is restarting.
      </span>
      <button
        type="button"
        onClick={props.onAction}
        className={`shrink-0 px-1 font-ui text-[11px] font-semibold text-warning underline underline-offset-2 ${FOCUS_RING}`}
      >
        Restart
      </button>
$ sed -n '102p' shell/ui/src/components/panel/AnswerStream.tsx
  if (state === "degraded") return <PanelBanner kind="degraded" />;
```

`onAction` is optional on that variant (`PanelBanner.tsx:44`) and never passed, so `Restart` is
a button whose click runs `undefined` — and the state it belongs to is never entered anyway
(`setLiveState` is called from six listeners, `App.tsx:422-475`, and none of them is a link
state).

**What it costs.** A person mid-question is told the wrong cause, offered a retry that hangs the
panel, and has no way to bring the assistant back that they can find; the app's own recovery
instruction lives in a tooltip the next capture erases. The design document describes a state
that ships as an unreachable gallery chip, so the next reviewer reads a promise the app does not
keep.

## 2. Solution

Make the brain link a state the shell announces and the panel shows: while the core is down the
panel carries the design's resting banner — "coming back" while a restart is still scheduled,
"not running" once the budget is spent — with an action that is real in the second case, and that
action restarts supervision with a fresh budget so the person never relaunches the app to get
their assistant back. A refused ask leaves the thinking state into that banner, and Retry while
resting asks for the restart instead of queueing into a dead link. RFC-0016 carries the
mechanism: the phase is a function of the restart counter, the banner is a link property rather
than a panel state so the answer stays readable, and the revive is a command that is refused
while a generation is alive.

| Rejected | Reason |
| --- | --- |
| Keep the tooltip and let the error banner stand | The tooltip is overwritten by the next capture (`lib.rs:464`, `:217`), and "Couldn’t reach the model" is a lie about the app's own process |
| A Retry that re-sends the ask | `BrainLink::send` refuses while the link is down (`brain.rs:52-58`); the retry repeats the failure with more animation |
| Lift the restart cap and retry forever | A persistent spawn failure loops child processes for the app's life; RFC-0002 §4.7 fixed max N for that reason |
| Relaunch the app from the banner | Throws away the thread, the windows and the tray state for a child process the app owns; `remember-the-panel-conversation` exists because a brain restart is the supported recovery |
| A tray item instead of the panel banner | The failed ask lands in the panel, and the tray menu's contents are fixed by `DESIGN.md:274-282`; a tray line is its own decision |
| One `resting` state with no phase | "Restarting" is false once the budget is spent — the wording would lie in the exact case the state exists for |

## Northstar

- **Metric:** Count of the feature's nine shipped recovery guarantees whose proof holds on this tree: the supervisor announces the link leaving and returning, the wire event names and payloads match what the panel listens for, a restart after giving up supervises again with a fresh budget, the resting banner shows both phases in their own words above the answer with the coming-back action disabled and the stopped action live, the spent-budget banner's Restart asks the shell for a restart, a refused ask ends in the resting banner with Retry requesting a restart and no queued ask, a Retry while a restart is scheduled sends nothing, an error that merely contains the refusal keeps the model's banner, and the shipped screenshot of the resting states exists. The three supervisor legs run their Rust tests; the five UI legs require `shell/ui` to type-check, pin the assertions inside each named test block of the shipping e2e specs, and pin the implementation wiring tokens in `App.tsx`, `ResultPanel.tsx`, `AnswerStream.tsx` and `PanelBanner.tsx` on non-comment source lines — they check that the specs still carry the assertions and the UI still wires them, not that a browser ran them — and the screenshot leg checks the committed image exists
- **Command:** `bash scripts/northstar/bring-the-brain-back.sh` → one number on stdout, exit 0 only at the target (anchors itself to the repo root and prints `0` with a non-zero status if it cannot find it; each Rust leg requires the exact test name in `cargo test --lib -- --list` and runs it with `--exact`, requiring `1 passed; 0 failed` in its run output, and cargo's output is printed on a failed leg; `shell/ui` must type-check before any UI leg counts; each UI leg extracts the named `test("…")` block from the spec — at any indentation, ending at the next test declaration — and requires the assertions inside that block plus the stable implementation wiring tokens on non-comment lines, so a matcher elsewhere in the file or a commented-out copy cannot satisfy it; a failed leg is named on stderr, and a `--list` failure is named once; the screenshot leg checks the committed image exists)
- **Target:** 9
- **Last measured:** 9 — 2026-12-23

## 3. Requirements

- [x] R1 — When a sidecar generation ends, the shell shall announce the brain link as `resting`
  with its phase — `restarting` while another attempt is still scheduled, `stopped` once the
  restart budget is spent — and shall announce it as `ready` when a generation has spawned, so
  the link's state is something the window is told and not something it guesses from a failed
  ask; the phase shall be a function of the restart counter alone, so both phases are a unit
  test and neither depends on timing. · evidence: docs/evidence/2026-12-11/bring-the-brain-back/R1.md
  - Serves: a dead assistant core that no surface can name.
  - Gate: `cd shell/src-tauri && cargo test --lib supervisor::tests::the_panel_hears_the_brain_leave_and_return` → `1 passed`
- [x] R2 — While the link is resting, the panel shall show the design's resting banner above
  whatever answer is on screen — never in place of it — with each phase in its own words:
  "Ruoxi is resting — the assistant core is coming back." while it is restarting, and "Ruoxi is
  resting — the assistant core is not running." once it has stopped; the banner's action shall
  be present in both phases, disabled while restarting and live while stopped, and a click in
  the stopped phase shall ask the shell to restart the brain. · evidence: docs/evidence/2026-12-11/bring-the-brain-back/R2.md
  - Serves: a resting banner whose words are untrue and whose `Restart` button runs nothing.
  - Gate: `cd shell/ui && pnpm exec playwright test e2e/resting.spec.ts` → `2 passed`
- [x] R3 — When the panel asks for a restart after the budget is spent, the shell shall supervise
  again with a fresh restart budget and announce `ready` once a generation has spawned, without
  the app being relaunched and without spawning a second sidecar while one is alive — a request
  made while a generation is running shall be refused with a reason the caller can read, not
  queued and not acted on. · evidence: docs/evidence/2026-12-11/bring-the-brain-back/R3.md
  - Serves: the only recovery being "quit and reopen the app", said in a tooltip.
  - Gate: `cd shell/src-tauri && cargo test --lib supervisor::tests::a_restart_after_giving_up_supervises_again` → `1 passed`
- [x] R4 — When an ask is refused because the link is down, the panel shall leave the thinking
  state into the resting banner instead of an endless orbit, and shall not show the model-error
  banner for a refusal the link itself made; Retry while the banner is up shall ask the shell to
  restart the brain rather than queue an ask into a dead link.
  · evidence: docs/evidence/2026-12-11/bring-the-brain-back/R4.md
  - Serves: a Retry that hangs the panel, and a dead process reported as a broken model.
  - Gate: `cd shell/ui && pnpm exec playwright test e2e/resting-ask.spec.ts` → `1 passed`
- [x] R5 — The PRD shall show the resting banner as it ships, in both phases, with the action
  that is live in the second.
  · evidence: docs/evidence/2026-12-11/bring-the-brain-back/R5.md
  - Serves: a review of a visual change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-11/bring-the-brain-back/ui-resting-banner.png` → exit 0

### Baseline gate

Every requirement also satisfies the repository gate: `bash ~/.orca/automations/nova-ai-loop/gate.sh`
prints `GATE: PASS` (the same commands are in `AGENTS.md` §4, runnable without the harness). R1 and
R3 touch the Rust shell, so they name their own `cargo test --lib` command above as well; R2 and R4
name the `shell/ui` Playwright run, which builds the production UI before it reads it; R5 names the
capture command in §4.

## 4. Visual

![The panel resting: the assistant core coming back, then not running with a live Restart action](docs/evidence/2026-12-11/bring-the-brain-back/ui-resting-banner.png)

The shipping `PanelBanner` in the two phases RFC-0016 §5 names, each above the answer it must not
take away, and the `stopped` phase with its action live. Captured from the panel's own dev-QA
state (`?view=panel&state=…`), the same way the `meeting`, `default-scope` and `timeline` groups
seed a state a browser has no shell to produce:

```bash
pnpm --dir shell/ui dev
node shell/ui/scripts/capture-design-screens.mjs --only resting \
  --out docs/evidence/2026-12-11/bring-the-brain-back
```

The image proves the words and the action; the events and the revive are proved by R1, R3 and
R4, because a browser has no child process to kill.

The image does not exist yet, and that is the proposal's honest state: it is written by the run
that implements R5, under that run's own `docs/evidence/<date>/` directory, because a picture of
a banner this PRD has not built would be a mock. A run that lands R5 later writes the image under
its own date and moves R5's `Gate:` and this embed to that path in the same commit that adds the
image, with a `### History` line naming the date.

## 5. Out of scope

- The restart schedule: `MAX_RESTARTS`, the backoff and the ping interval stay RFC-0002 §4.7's
  (`supervisor.rs:28-45`); this PRD spends a new budget on request, it does not change how one is
  spent.
- A tray menu control for the brain: a tray line is its own decision, and the tray menu's
  contents are `DESIGN.md:274-282`'s.
- Reviving without a person: a timer that respawns after giving up hides a persistent fault.
- An OS notification, an alert dialog or a crash report: a dependency, a permission and an egress
  question, not a state.
- Anything the brain does about being restarted: `ping`, `health` and `session.ask` already exist,
  and the sidecar is not told that it was respawned.
- Replaying an ask that was refused once the brain is back: the person's question is theirs to
  resend, and R4's Retry is the affordance.
- The panel's other states, and the error banner's own words for a model failure
  (`PanelBanner.tsx:60-62`): unchanged.
- Windows/Linux behaviour beyond the same state machine.
- The design's colours, glyph or layout: only the `stopped` phase's line and the action's enabled
  state move, and `DESIGN.md:271` is updated with the implementation commit.

## 6. History

- 2026-12-11 — PRD written, with RFC-0016 as its decision. No code.
- 2026-12-11 — R1 ticked: the supervisor announces `panel:ready` and
  `panel:resting {phase}` from `phase_for(restarts)`, a pure function of the
  counter. Evidence: `docs/evidence/2026-12-11/bring-the-brain-back/R1.md`. The
  give-up arm still returns; R3 keeps the supervisor listening.
- 2026-12-11 — R2 ticked: the panel listens to those two events, renders the
  banner above the answer in each phase's own words, and the action asks the
  shell for `brain_restart` — the command R3 registers. The dev-QA harness seeds
  the phase with `?resting=` because a browser has no child process to kill.
  Evidence: `docs/evidence/2026-12-11/bring-the-brain-back/R2.md`.
- 2026-12-11 — R3 ticked: `Revive` holds the restart counter and the click's
  permit, `supervisor::run` waits on it in the `stopped` phase instead of
  returning, and `brain_restart` answers `Err("brain is running")` unless the
  budget is spent — so a revive pays for a fresh budget and a stray click
  cannot spawn a second sidecar. Evidence:
  `docs/evidence/2026-12-11/bring-the-brain-back/R3.md`.
- 2026-12-11 — R4 ticked: Retry with the resting banner up sends
  `brain_restart` instead of queueing an ask, and a `session_ask` the link
  refused (`"brain offline"`, `brain.rs:52-58`) ends the orbit in that banner —
  keeping the answer on screen and never painting the model-error banner.
  Evidence: `docs/evidence/2026-12-11/bring-the-brain-back/R4.md`.
- 2026-12-11 — R5 ticked: the `resting` capture group shoots the shipping panel
  in both phases and both themes, and the image is committed at the path §4
  embeds — `restarting` with the action disabled, `stopped` with `Restart` live,
  each above the answer it keeps. Evidence:
  `docs/evidence/2026-12-11/bring-the-brain-back/R5.md`.
- 2026-12-16 — Northstar added and measured at 9/9: the three supervisor tests
  (`the_panel_hears_the_brain_leave_and_return`,
  `the_announcement_names_the_events_the_panel_listens_for`,
  `a_restart_after_giving_up_supervises_again`) pass, the resting e2e harness
  pins both phases and the refused-ask Retry path, and the shipped screenshot
  exists. Evidence: `docs/evidence/2026-12-16/bring-the-brain-back/northstar.md`.
- 2026-12-16 — answered #173's review: the command moved to
  `scripts/northstar/bring-the-brain-back.sh`, the UI legs now extract each
  named test block before matching its assertions, and the metric says the UI
  legs pin spec assertions rather than claiming a browser ran; re-measured 9/9
  on the branch tree. `## Northstar` stays unnumbered because
  `docs/templates/prd.md` defines it that way.
- 2026-12-20 — re-measured the northstar at 9/9 on the stage-synced tree
  (`bash scripts/northstar/bring-the-brain-back.sh` printed `9`, exit 0).
  Audited the feature's user-visible path after the stage merge — the resting
  banner in both phases, the stopped phase's `Restart`, the spent-budget
  `degraded` banner's `Restart`, and the refused-ask `Retry` — each is wired to
  `brain_restart` or `session_ask` as its phase allows and covered by the
  resting e2e specs; no dead control or friction found. Evidence:
  `docs/evidence/2026-12-20/bring-the-brain-back/northstar.md`.
- 2026-12-20 — answered #205's review: the northstar script now type-checks
  `shell/ui` before any UI leg counts, checks the implementation wiring in
  `App.tsx`, `ResultPanel.tsx`, `AnswerStream.tsx` and `PanelBanner.tsx`
  alongside the spec assertions, prints cargo output on a failed leg, matches
  test blocks at any indentation, and uses here-strings instead of pipelines;
  the 2026-12-20 evidence carries the honest UI-leg wording. Re-measured 9/9.
- 2026-12-20 — answered #205's second review: restored `set -o pipefail`, runs
  each Rust leg with `--exact`, matches stable UI wiring tokens on non-comment
  source lines, pins the restarting-phase guard independently in the Retry
  leg, and spells out the type-check and source pins in the metric wording.
  Re-measured 9/9.
- 2026-12-23 — re-measured the northstar at 9/9 on the stage-synced tree
  (`bash scripts/northstar/bring-the-brain-back.sh` printed `9`, exit 0). The
  at-target user-visible audit found one real gap: a voice/PTT ask refused by
  the down link was dropped in silence (Rust logged it or discarded it), so
  the panel stayed on “Transcribing…” forever. Both voiced routes now emit
  the exact refusal as `panel:error` and the panel leaves the turn into the
  resting banner through the same branch as the typed ask, never the
  model-error banner; pinned by new e2e and Rust tests. Evidence:
  `docs/evidence/2026-12-23/bring-the-brain-back/northstar.md`.
- 2026-12-23 — answered #246’s review: the hidden-panel PTT route now raises
  the panel before emitting a refusal, `BRAIN_OFFLINE` is the one Rust-side
  source of the exact refusal string (the panel test derives from it), and
  the northstar block extractor also ends a block at `test.describe(` /
  `test.skip(`; re-ran the gate and the northstar at 9/9.
