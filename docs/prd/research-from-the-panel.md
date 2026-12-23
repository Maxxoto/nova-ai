---
feature: research-from-the-panel
branch: feat/research-from-the-panel
base: stage
rfc: docs/rfc/RFC-0021-research-from-the-panel.md
surface: ui
visual: true
order: 220
depends: []
---

# Start a research job from the panel

- **Owner:** Maxxoto
- **Status:** Proposed — awaiting review
- **Refs:** QA bug #255 · `shell/src-tauri/src/brain.rs:116` (`research_start`) ·
  `shell/src-tauri/src/lib.rs:118` (command registered) ·
  `shell/src-tauri/src/supervisor.rs:442,561` (`stream_research`) ·
  `shell/src-tauri/src/ask.rs:665` (`finish_ask` always sends `session.ask`) ·
  `shell/ui/src/App.tsx:593-631` (research events listened to, never started) ·
  `shell/ui/src/components/panel/AnswerStream.tsx:163` (the only ask control is the PTT
  pill) · `docs/evidence/2026-12-10/research-assistant/R6.md` ("the user-facing trigger
  that starts a research job is not in R1–R8") · `README.md:45` (the panel never takes
  keyboard focus)

## 1. Problem

The research job works in the brain, but nobody can start it from the app. The shell
command exists and is registered, the supervisor streams its plan/steps/brief into the
panel, and the panel listens for every event — yet the shipping UI never calls it:

```
$ git grep -n "research_start" -- shell/ui/src | wc -l
       0
$ git grep -n "research_start" -- shell/src-tauri/src
shell/src-tauri/src/brain.rs:116:pub fn research_start(brain: tauri::State<BrainLink>, question: String) -> Result<(), String> {
shell/src-tauri/src/lib.rs:118:            brain::research_start,
```

The panel's ready-to-ask state shows one control, a push-to-talk pill whose label is
`Hold ${hotkeyLabel} to ask` (`shell/ui/src/components/panel/AnswerStream.tsx:163`).
Releasing that take always builds an unboxed ask and sends `session.ask`
(`shell/src-tauri/src/ask.rs:665`). There is no Ask/Research choice, no `research_start`
call, and the only way to see a research job is the dev-QA query `?research=plan|brief`
(`shell/ui/src/App.tsx:195-203`). The feature's own R6 evidence says the trigger is not in
R1–R8, and QA bug #255 reproduced the gap in the running app: no panel control, tray item,
hotkey or Settings row starts a job.

Cost: a user who wants a cited, multi-source brief from the shipped app cannot get one;
the feature's eight ticked requirements and 8/8 northstar describe a job that is dead code
from the user's side.

## 2. Solution

Add a visible **Ask / Research** choice to the panel's ready-to-ask state. Choosing
Research marks the next push-to-talk take as a research job — the pill and its note say
so — and on release the spoken transcript is sent to the existing research job
(`research.start`) instead of a three-step ask. The panel keeps its non-activating promise
because the question is still spoken, not typed, and the job's plan, live steps, budget and
cited brief render through the event path `research-assistant` R6 already built.

| Rejected | Reason |
| --- | --- |
| Typed question field in the panel | The panel never takes keyboard focus (`README.md:45`, RFC-0002 §4.4), and clicking it already activates the app as bug #238; a typed entry would regress that promise or need a new focused surface |
| Tray item or new global hotkey "Research…" | Hides mode and progress outside the panel, adds another accelerator to configure, and still needs a question path |
| Auto-route long/keyword-matched questions to research | The user cannot tell whether their words will spend 3 steps or a 12-step minute-long job |
| Separate research window | Adds window placement, focus and accessibility work for one control and duplicates the panel's streaming/brief view |
| Leave the dev-QA `?research=` query as the entry | Not a user surface; bug #255 stays open and the job remains unreachable |

## Northstar

- **Metric:** Count of the four guarantees that hold: the panel offers an Ask/Research choice that labels the next push-to-talk take, a Research take sends its transcript to `research.start` while Ask still sends `session.ask`, empty/cancelled/refused takes start no job and leave the panel ready, and the PRD shows the shipping research-ready and running states as an image
- **Command:** `bash scripts/northstar/research-from-the-panel.sh` → one number on stdout, exit 0 only when the count equals the target
- **Target:** 4
- **Last measured:** 0 — 2026-12-24

## 3. Requirements

- [x] R1 — In the panel's ready-to-ask state, the panel shall offer a visible Ask/Research
  choice defaulting to Ask; choosing Research shall relay that mode to the shell and label
  the push-to-talk take as a research job, while choosing Ask shall restore the ordinary
  ask label.
  - Serves: no control in the app lets a user choose a research job instead of an ask.
  - Gate: `cd shell/ui && pnpm exec playwright test tests/panel-research.spec.ts -g "choosing Research labels the take and tells the shell"` → `1 passed`
  - evidence: docs/evidence/2026-12-24/research-from-the-panel/R1.md
- [x] R2 — When a push-to-talk take in Research mode ends with a usable transcript, the
  shell shall send that transcript as `{ "question": … }` to `research.start` and shall not
  send `session.ask` or take/attach a screen capture; an Ask-mode take shall keep sending
  `session.ask` with the capture it already uses.
  - Serves: the spoken question always goes to a three-step ask, so a research job can never be started.
  - Gate: `cd shell/src-tauri && cargo test --lib research_mode_sends_research_start_and_ask_still_sends_session_ask` → `1 passed`
  - evidence: docs/evidence/2026-12-24/research-from-the-panel/R2.md
- [x] R3 — When a Research-mode take is cancelled, hears no usable speech, or the brain
  link refuses the job, no research job shall start and the panel shall return to its
  research-ready state (an offline refusal showing the existing resting banner), never
  staying stuck in transcribing or thinking with a stale brief.
  - Serves: a failed or empty take must not leave a spinner or spend a research budget.
  - Gate: `cd shell/ui && pnpm exec playwright test tests/panel-research.spec.ts -g "a refused or empty research take leaves the panel ready"` → `1 passed`
  - evidence: docs/evidence/2026-12-24/research-from-the-panel/R3.md
- [x] R4 — The PRD shall show the panel's research-ready state with Research selected and
  a running research job with its plan and step visible.
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-24/research-from-the-panel/ui-research-mode.png` → exit 0
  - evidence: docs/evidence/2026-12-24/research-from-the-panel/R4.md

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. R2 touches Rust and
names its own `cargo test --lib` command above; R1, R3 and R4 touch the UI and name their
own Playwright/image commands.

## 4. Visual

![The panel's Ask/Research choice with Research selected and a running research job](docs/evidence/2026-12-24/research-from-the-panel/ui-research-mode.png)

The target image shows the shipping `ResultPanel` in the dawn and night themes: first the
research-ready state with the Ask/Research choice on Research and the pill reading
`Hold ⌥⇧V to research`, then a running research job with its plan and step caption
(`Step 5 of 12 — web_fetch`). Once R4 lands, capture it from the shipping components with
`node shell/ui/scripts/capture-design-screens.mjs --only research-mode --out docs/evidence/2026-12-24/research-from-the-panel`.

## 5. Out of scope

- Typed research questions in the panel: the panel stays non-activating and voice-first.
- New tray menu items, hotkeys or a separate research window.
- Changing the research job's plan, budget, fetching, citation guard, saving or offline
  behavior (owned by `research-assistant` R1–R8).
- Persisting the selected mode across app restarts or storing it in Settings.
- Background or screen-triggered research jobs.

## 6. History

- 2026-12-24 — R4: the PRD shows `ui-research-mode.png`, captured from the shipping
  `ResultPanel` by the new `research-mode` group in `capture-design-screens.mjs`: the
  research-ready state with Research selected and the pill `Hold ⌥⇧V to research` beside
  a running research job with its plan and `Step 5 of 12 — web_fetch`, in both themes;
  `docs/evidence/2026-12-24/research-from-the-panel/R4.md` records the gate.
- 2026-12-24 — R3: a cancelled, empty or refused Research take starts no job and returns
the panel to its research-ready state (the link refusal with the existing resting
banner), clears any stale plan/step, and a whitespace-only transcript is no longer usable
speech in the shell; `docs/evidence/2026-12-24/research-from-the-panel/R3.md` records the
gate.
- 2026-12-24 — R2: a Research-mode take sends its transcript to `research.start` with
  `{ "question": … }` and takes no capture, while Ask mode keeps the capture-scoped
  `session.ask` path; the selected mode is snapshotted with the take's generation;
  `docs/evidence/2026-12-24/research-from-the-panel/R2.md` records the gate.
- 2026-12-24 — R1: the panel ready state offers Ask/Research (default Ask), sends
  `set_ask_mode` to the shell and labels the Research take `Hold … to research`;
  `docs/evidence/2026-12-24/research-from-the-panel/R1.md` records the gate.
- 2026-12-24 — Review pass: the Visual section now names the target image rather than a
  capture already made, and RFC-0021 settles the `set_ask_mode`/`research_start` boundary,
  the Research-only helper, and `depends: []` versus the shipped runtime contract.
- 2026-12-24 — PRD written from QA bug #255 and the research-assistant R6 evidence note;
  a refinement that makes the shipped research job reachable from the panel.
- 2026-12-24 — Renumbered the governing RFC to RFC-0021 because RFC-0020 was already
  claimed by `RFC-0020-research-entry-point.md`, which broke the docs gate.
