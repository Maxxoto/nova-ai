# RFC-0020 — Research mode on the panel's push-to-talk path

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-0001](RFC-0001-desktop-companion.md) (Ruoxi desktop companion)
- **Relates to:** [RFC-0002](RFC-0002-platform-shell.md) (panel, PTT and IPC) · [RFC-0007](RFC-0007-agent-brain.md) (the sidecar and its model seam) · [RFC-0009](RFC-0009-privacy-offline.md) (offline mode and egress)
- **Covers (PRD):** [`docs/prd/research-from-the-panel.md`](../prd/research-from-the-panel.md)
- **Measured on:** macOS 26.0.1, Apple M4, debug shell build from `origin/stage` `984609cf`
- **Milestone:** post-M3 — a refinement of the shipped `research-assistant` feature

---

## 1. Summary

The research job is built but no user control starts it. `brain::research_start` is a
registered Tauri command (`shell/src-tauri/src/brain.rs:116`, `shell/src-tauri/src/lib.rs:118`)
and the supervisor already streams `research.start` through `stream_research`
(`shell/src-tauri/src/supervisor.rs:442`, `:561`), while the panel listens for every
research event (`shell/ui/src/App.tsx:593-631`) — yet `shell/ui/src` has zero callers of
`research_start`:

```
$ git grep -n "research_start" -- shell/ui/src | wc -l
       0
```

The only visible entry in the panel's ask stage is the push-to-talk pill labelled
`Hold ${hotkeyLabel} to ask` (`shell/ui/src/components/panel/AnswerStream.tsx:163`), and
its release path always sends `session.ask` (`shell/src-tauri/src/ask.rs:665`). The
feature's own R6 evidence records that "the user-facing trigger that starts a research job
is not in R1–R8" (`docs/evidence/2026-12-10/research-assistant/R6.md`), and QA bug #255
reports the same gap from the running app.

**The decision:** add a visible **Ask / Research** choice to the panel's ready-to-ask state.
Choosing Research labels the next push-to-talk take as a research job; the shell holds that
mode in the existing ask state and, on a usable transcript, sends the utterance to
`research.start` instead of `session.ask`. No keyboard input is added to the panel, so its
non-activating promise (`README.md:45`, RFC-0002 §4.4) is unchanged; the existing
`research.plan` / `agent.tool_step` / token / brief stream renders the job exactly as
`research-assistant` R6 already does.

## 2. Motivation

- **A user cannot start the feature they were sold.** All eight research-assistant
  requirements are ticked and its northstar is 8/8, yet the running app has no control that
  calls `research_start`; the only way to see a research job is the dev-QA query
  `?research=plan|brief` (`shell/ui/src/App.tsx:195-203`), which is not a user surface.
- **The existing voice path is one branch away from working.** The shell already records,
  transcribes and emits the utterance before `brain.send("session.ask", …)`
  (`shell/src-tauri/src/ask.rs:584-684`); the research job already exists behind
  `research.start`. Without a mode, every spoken question spends the 3-step ask budget and
  research stays unreachable.
- **Typing into the panel would break a core promise.** The product promise is that the
  panel never takes keyboard focus from the user's work (`README.md:45`), and QA bug #238
  already reports clicking the panel activating it as a defect. A research entry that needs
  a focused text field would either regress that promise or need a new activation flow for
  one control.
- **A silent auto-route would hide a 12-step spend.** Deciding by question length or
  keywords whether a take becomes an ask or a minute-long research job makes the outcome
  unpredictable; a visible mode and pill label let the person choose before speaking.

## 3. Scope

### In

1. A visible Ask / Research choice in the panel's ready-to-ask state, defaulting to Ask,
   with the push-to-talk pill label and note reflecting the selected mode.
2. An ask mode held with the existing ask state in the shell and a `set_ask_mode` Tauri
   command the panel calls when the choice changes.
3. Routing a usable Research-mode transcript to `research.start` with
   `{ "question": <transcript> }`, without taking or attaching a screen capture; Ask mode
   keeps sending `session.ask` exactly as today.
4. Empty, cancelled and refused takes leave no job running and return the panel to its
   ready/resting state.
5. One captured evidence image of the shipping panel's Research-ready state and a running
   research job, in the dawn and night themes.

### Out

- **Typed research questions inside the panel** — the panel is non-activating and never
  takes keyboard focus (`README.md:45`); a typed entry would break that promise or need a
  separate focused window, which is its own design.
- **A tray item or new global hotkey** — the panel's pill and the existing PTT chord already
  share one ask state; another accelerator would add configuration and discovery cost for
  the same job.
- **Changing the research job itself** — plan, 12-step budget, fetching, citation guard,
  memory/vault saving and offline behavior are `research-assistant` R1–R8 and stay as they
  are.
- **Remembering the mode across app restarts** — the mode is a visible per-session choice,
  not a persisted setting; a saved hidden mode could turn a later ordinary ask into a
  research job.
- **Background or screen-triggered research** — the person still starts every job with a
  push-to-talk take.

## 4. Detailed Design

### 4.1 What the system does today

`ask::finish_ask` (`shell/src-tauri/src/ask.rs:584`) transcribes a released take and, for a
usable utterance, emits `panel:transcript` and builds one unboxed ask through
`crate::unboxed_ask_for` (`:651-664`) before sending `session.ask` (`:665`). The panel's
`pttStart` / `pttStop` commands only open and close the microphone
(`shell/ui/src/App.tsx:693-705`), and the pill in the ask stage is the only visible
control (`shell/ui/src/components/panel/AnswerStream.tsx:163`).

`brain::research_start` validates a non-empty question and sends
`research.start` (`shell/src-tauri/src/brain.rs:116-121`), the supervisor's
`stream_research` / `pump_research` (`shell/src-tauri/src/supervisor.rs:561-640`) maps the
sidecar stream to `panel:research_plan`, `panel:tool_step`, `panel:token`,
`panel:complete` and `panel:aborted`, and the panel already listens to all of them
(`shell/ui/src/App.tsx:593-631`). No UI code invokes `research_start`.

### 4.2 The decision

Put a two-option Ask / Research choice beside the existing PTT pill in the panel's ask
state. The choice is held in React state for the panel session and mirrored into the
shell's existing ask state through a `set_ask_mode` command; `finish_ask` branches on that
mode after transcription. Research mode sends `research.start` with the transcript as
`question` and takes no capture; Ask mode is unchanged. The panel never invokes
`research_start`: it invokes only `set_ask_mode`, so the PRD's
`git grep -n "research_start" -- shell/ui/src | wc -l` stays 0 as before-state evidence,
not a post-change assertion; R1's boundary is the `set_ask_mode` invoke. In the shell,
`finish_ask` sends `research.start` directly over the existing `BrainLink` (the same link
its `session.ask` branch uses), through a shared validation/send helper
`brain::send_research(&BrainLink, String)` that the registered `brain::research_start`
command also delegates to. `brain::research_start` stays registered in `lib.rs` for direct
Tauri callers; it is not the panel's path.

| Option | Cost | Why rejected |
| --- | --- | --- |
| Typed question field in the panel | Panel focus/activation work; likely regresses bug #238 | Breaks "never takes keyboard focus" (`README.md:45`, RFC-0002 §4.4); the panel is non-activating by design |
| Tray menu item / new global hotkey "Research…" | New menu string, hotkey config, and a second entry state | No visible progress or mode in the panel; still needs a way to give the question; a hidden trigger duplicates the PTT path |
| Auto-route long or keyword-matched questions to research | No new control | Spends a 12-step research budget or a 3-step ask budget unpredictably; the user cannot tell which job their words will start |
| Separate research window | New window, placement/vibrancy and focus work | Reuses none of the panel's streaming/brief view for a control that needs one field; adds a surface to maintain |
| Keep the dev-QA `?research=` view only | No work | Not reachable from the shipping UI; bug #255 stays open and the feature remains dead code |
| Add a third microphone/PTT command pair for research | Duplicate lifecycle | Duplicates recording/cancel/transcribe state that `ask.rs` already owns and guards with one generation lock |

Mode is not persisted in `settings.json`. It lives in the in-memory `AskState` beside the
phase and generation, defaults to `Ask` at launch, and the panel's choice is rendered on
screen (`Research` selected and the pill reading `Hold … to research`) so a take can never
silently spend a research budget.

### 4.3 Measurement protocol

Fixture: the shipping panel UI driven through the Playwright harness with a stubbed
`__TAURI_INTERNALS__` boundary (the pattern already used by
`shell/ui/tests/panel-write.spec.ts`), plus a pure Rust routing test that needs no
microphone or app handle. Command: `bash scripts/northstar/research-from-the-panel.sh`
prints one number on stdout and exits 0 only at target 4:

1. the panel offers Ask / Research, defaults to Ask, and selecting Research invokes
   `set_ask_mode` and labels the next take as research;
2. a Research-mode usable transcript routes to `research.start` with `{question}` and an
   Ask-mode take still routes to `session.ask`;
3. a cancelled or empty take sends nothing, and a refused/offline start leaves the panel in
   its ready/resting state;
4. the evidence image `docs/evidence/2026-12-24/research-from-the-panel/ui-research-mode.png`
   exists and is embedded in the PRD.

Run on the same build; target is 4/4 with the repository gate green.

### 4.4 Packaging

No new dependency, model, permission or network path is added. The change is confined to
the existing React panel and the Tauri shell commands compiled into the current bundle;
the research job continues to use the sidecar, search key and offline policy already in
place. The evidence image is generated by the existing
`shell/ui/scripts/capture-design-screens.mjs` generator with a new `research-mode` group.

### 4.5 Rollback

The mode and the UI control are additive and in-memory; no settings schema, capture-store
schema, sidecar method or vault format changes. Reverting the single shell+UI commit removes
the choice and restores `finish_ask`'s unconditional `session.ask` path; the
`brain::research_start` command and the research sidecar remain as they are today, so no
migration or cleanup is needed.

## 5. Interfaces and data structures

- `ask::AskMode` — enum `Ask | Research`, part of the existing `AskState` guarded by
  `ASK_STATE` in `shell/src-tauri/src/ask.rs`; defaults to `Ask`.
- `ask::set_ask_mode(mode: &str) -> Result<(), String>` — accepts `"ask"` or `"research"`,
  rejects anything else, updates the mode under the ask lock.
- Tauri command `set_ask_mode { mode: "ask" | "research" }` — registered beside the
  existing ask commands in `shell/src-tauri/src/lib.rs` and invoked by the panel when the
  choice changes.
- Pure routing helper `ask::research_request(transcript: &str) -> (&'static str, Value)` —
  Research-only, returning `("research.start", {"question": transcript})` so the unit gate
  can drive it from a transcript alone. Ask mode never calls this helper: `finish_ask`
  keeps the existing `unboxed_ask_for` path that builds `("session.ask", params)` from
  capture and selection. The panel's spec drives the `set_ask_mode` command boundary.
- `brain::send_research(&BrainLink, String)` — validates a non-empty question and sends
  `research.start`; shared by `finish_ask` and the registered `brain::research_start`
  command.
- `AskMode::Research` does not call `unboxed_ask_for`, `take_unboxed_capture`,
  `live_context::attach_frames` or `insert::read_selection_for_ask`: a research job is about
  the spoken question and must not write a capture row or attach a screenshot.
- UI state `askMode: "ask" | "research"` in `shell/ui/src/App.tsx`, passed to
  `ResultPanel` / `AnswerStream`, plus the pill label `Hold <hotkey> to research` and its
  note when Research is selected.
- No new sidecar method or event; `research.start`, `research.plan`, `agent.tool_step`,
  `panel:research_plan`, `panel:tool_step`, `panel:token`, `panel:complete`,
  `panel:aborted` and `panel:error` stay as `research-assistant` defined them.

## 6. Risks and failure modes

| Risk | How it shows up | Mitigation |
| --- | --- | --- |
| A user forgets Research is selected and later asks a normal question | Next take spends up to 12 steps instead of 3 | Selected option is visible and the pill label explicitly says "to research"; mode defaults to Ask on launch and is not persisted |
| Empty or cancelled take starts a research job | Sidecar receives an empty/partial question and burns a job | Empty/cancel arms return before the mode branch and emit the existing `panel:ask_cancelled`; no `research.start` is sent |
| Research mode still captures the screen | An unrelated screenshot row appears in the timeline | Research branch skips `unboxed_ask_for`/capture/selection helpers; covered by the routing test |
| Brain link is offline or refuses the job | Panel could sit in transcribing forever or hide the failure | `finish_ask` emits the existing `refused_ask_event` (`panel:error` with `brain offline`); the panel's `leaveOnLinkRefusal` shows the resting banner and returns to the ready state |
| Mode changes while a take is in flight | Release uses a different mode than the label the user saw | Capture the mode with the generation when the take is claimed and use that captured mode on release; state lock already serializes begin/finish/cancel |
| Panel UI test stubs drift from the real shell command | Test passes while the app calls a missing command | Gate names `set_ask_mode` on the invoke boundary and the Rust registry includes it; the panel test asserts the exact command and arg |

## 7. Open questions

None blocking the first slice. Whether a later slice should offer typed research
questions in a dedicated focused surface (for example a Settings/Timeline entry) is a
separate product decision and is out of scope here.

## 8. Dependencies

| Dependency | Kind | Version or pin | Why |
| --- | --- | --- | --- |
| `research-assistant` | PRD | `docs/prd/research-assistant.md` | Owns the research job, its budget, stream and panel rendering this refinement reaches |
| [RFC-0002](RFC-0002-platform-shell.md) | RFC | current | Panel, PTT lifecycle and IPC contract the mode rides on |
| [RFC-0007](RFC-0007-agent-brain.md) | RFC | current | Sidecar `research.start` method and event stream |
| [RFC-0009](RFC-0009-privacy-offline.md) | RFC | current | Offline/egress behavior the research job already follows |

`research-assistant` is already shipped on `stage` (all eight PRD boxes ticked and its
`research.start` path present), so it is a runtime contract this refinement reaches, not an
unmet blocker. The PRD's `depends: []` lists only dependencies that must be carried or
awaited at branch cut, and none is open; RFC-level runtime references stay recorded in
this table.

## 9. Acceptance mapping

| RFC section | Decision | PRD requirement | Gate |
| --- | --- | --- | --- |
| §4.2, §5 | Ask / Research choice is visible, defaults to Ask, calls `set_ask_mode` and labels the pill | `R1` | `cd shell/ui && pnpm exec playwright test tests/panel-research.spec.ts -g "choosing Research labels the take and tells the shell"` → `1 passed` |
| §4.2, §5 | Research-mode transcript routes to `research.start` with `{question}` and no capture; Ask stays `session.ask` | `R2` | `cd shell/src-tauri && cargo test --lib research_mode_sends_research_start_and_ask_still_sends_session_ask` → `1 passed` |
| §4.2, §6 | Cancelled/empty/refused takes start nothing and leave the panel ready/resting | `R3` | `cd shell/ui && pnpm exec playwright test tests/panel-research.spec.ts -g "a refused or empty research take leaves the panel ready"` → `1 passed` |
| §4.3, §4.4 | Evidence image shows the shipping panel's research-ready and running state | `R4` | `test -s docs/evidence/2026-12-24/research-from-the-panel/ui-research-mode.png` → exit 0 |

## 10. Milestone alignment

Post-M3 refinement of a shipped feature, ranked ahead of new adjacent scope because
`research-assistant` is currently unreachable from the app (QA bug #255). It unblocks every
later research improvement (typed questions, saved briefs discovery, source filters) by
giving them a real user entry point.

## 11. Changelog

- 2026-12-24 — Review pass: pinned `finish_ask` to the brain link through a shared
  `brain::send_research` helper, stated that the panel calls only `set_ask_mode`, made the
  routing helper Research-only, and separated the shipped `research-assistant` runtime
  contract from the PRD's `depends: []` branch-cut list.
- 2026-12-24 — RFC written from QA bug #255, the `research-assistant` R6 evidence note and
  `shell/ui/src` callers of `research_start`.
