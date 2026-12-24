---
feature: start-a-research-job
branch: feat/start-a-research-job
base: stage
rfc: docs/rfc/RFC-0026-start-a-research-job.md
surface: ui
visual: true
order: 260
depends: []
---

# Start a research job from the app

- **Owner:** Maxxoto
- **Status:** Complete — R1–R4 landed (tray entry, start path, question window, capture)
- **Refs:** QA issue #255 · `shell/src-tauri/src/lib.rs:124` (`brain::research_start`
  registered) · `shell/src-tauri/src/brain.rs:116-121` (the command, with no window or
  panel step) · `shell/src-tauri/src/tray.rs:568-676` (the menu, no research row) ·
  `shell/ui/src/App.tsx:339-377` (the views, no research view) ·
  `shell/src-tauri/src/panel.rs:540-620` (the panel is non-activating, so it cannot host
  a typed field) · `docs/evidence/2026-12-10/research-assistant/R6.md:105-109` ·
  RFC-0026 §4.2

## 1. Problem

The research assistant is built and unreachable from the desktop app. The sidecar plans
sub-questions, runs a 12-step search/fetch loop, drops uncited findings, and saves the
brief; the shell has a command that starts it, the supervisor streams its progress into
the panel, and the panel renders the plan, steps and brief. Nobody can ask it anything:

```
$ grep -rn "research_start" shell/ui/src shell/ui/tests | wc -l
       0
$ grep -rn "research" shell/src-tauri/src/tray.rs | wc -l
       0
$ grep -n 'params.get("view")' shell/ui/src/App.tsx
339:  const panelView = params.get("view") === "panel";
341:  const onboardingView = params.get("view") === "onboarding";
342:  const overlayView = params.get("view") === "overlay";
343:  const settingsView = params.get("view") === "settings";
344:  const timelineView = params.get("view") === "timeline";
348:  const promptView = params.get("view") === "meeting-prompt";
361:  const indicatorView = params.get("view") === "meeting-indicator";
377:  const noteView = params.get("view") === "capture-note";
```

`research_start` is defined at `shell/src-tauri/src/brain.rs:116` and registered at
`shell/src-tauri/src/lib.rs:124`, but zero UI callers exist; the tray menu
(`shell/src-tauri/src/tray.rs:568-676`) offers Show Result Panel, captures, Start Meeting,
Timeline and Settings with no Research row; and `App.tsx` has no research view. The PRD's
own R6 evidence recorded the hole: *"The user-facing trigger that starts a research job is
not in R1–R8"* (`docs/evidence/2026-12-10/research-assistant/R6.md:105-109`). QA issue
#255 reproduced it in the running app: no panel, tray, hotkey or Settings control starts
a job, so R6 (streaming progress and Esc-abort) and R7 (saved brief) cannot be exercised
by a person.

Cost: the feature's nine boxes are ticked and its northstar is 8/8 while a user who
wants a researched answer has no way to ask for one; they leave the app and search in a
browser, and the local brief stays unreachable.

## 2. Solution

Give the research job one front door: a **Research…** item in the tray menu that opens a
small, focusable question window. The person types a question and submits it; the existing
`research_start` command trims it, sends `research.start`, hides the question window, and
shows the result panel where the plan, every step and the finished brief stream as they
already do. A blank question is refused in place, a question submitted while a research
job is already streaming is refused without starting a second job, Esc or Cancel closes
the window without starting a job and discards the draft, and a refused start (for
example `brain offline`) keeps the window open with the typed question and the shell's
sentence. The result panel stays non-activating; the question window is an ordinary
decorated window, like Settings and Timeline.

| Rejected | Reason |
| --- | --- |
| Put a question input in the result panel | The panel is deliberately non-activating (`panel.rs:540-620`); a focusable field there would either not accept typing or make the panel steal keyboard focus from the app underneath (QA #238) |
| Put the control in a Settings tab | Settings holds preferences; a question is not a setting, and it adds a deeper path (tray → Settings → tab → type) for the common action |
| Add a global shortcut for Research now | A new registered shortcut and validation/settings surface before the basic entry point is proven; a shortcut can be added later without changing this window |
| Let `research_start` run silently and wait for the user to open the panel | The job would run unseen; starting a research job must show its plan and progress |
| Start a job from the tray click with no question | A research job needs a question; `research_start` already refuses an empty one instead of spending the 12-step budget |
| Build a second research loop in the shell | The planner, fetch guard and citation check live in the sidecar; duplicating them would drift from `research-assistant` |

## Northstar

- **Metric:** Count of the three end-to-end guarantees that hold: the tray offers a working `Research…` entry that opens a focused question window, submitting a typed question sends `research.start` and shows the panel while a blank question is refused and Esc cancels without starting, and the committed capture shows the question window
- **Command:** `bash scripts/northstar/start-a-research-job.sh` → one number on stdout, exit 0 only when the count equals the target
- **Target:** 3
- **Last measured:** 3 — 2026-12-24

## 3. Requirements

- [x] R1 — When the app is running, the tray menu shall offer one `Research…` item that
  opens a decorated, focusable research question window for `?view=research`, focusing the
  already-open window instead of creating a second one.
  - Serves: "no panel, tray, hotkey or Settings control starts a research job".
  - Gate: `cd shell/src-tauri && cargo test --lib the_tray_offers_a_research_entry_point` → `1 passed` · evidence: docs/evidence/2026-12-24/start-a-research-job/R1.md
- [x] R2 — When `research_start` receives a question, the shell shall trim it, refuse a
  whitespace-only question and a question submitted while a research job is already
  streaming without sending anything, and on an accepted question send `research.start`
  with the trimmed text, hide the research question window, and show the result panel; on
  a refusal (`brain offline`, empty, or a job already running) it shall leave the question
  window open and show the refusal instead of hiding it.
  - Serves: the existing command has no path from the app to a visible running job.
  - Gate: `cd shell/src-tauri && cargo test --lib starting_research_hides_the_question_window_and_shows_the_panel` → `1 passed` · evidence: docs/evidence/2026-12-24/start-a-research-job/R2.md
- [x] R3 — In the research question window, typing a question and submitting it (button
  or Enter) shall focus the field on open, call `research_start` with the trimmed question,
  refuse a blank question in place without invoking the shell, close the window on Esc or
  Cancel without starting a job and clear the draft, and — when `research_start` rejects —
  keep the typed question and show the shell's refusal sentence verbatim.
  - Serves: the typed trigger must be honest about blank input and shell refusals, not
    silently do nothing or discard what the person typed.
  - Gate: `pnpm --dir shell/ui exec playwright test tests/research-window.spec.ts` → `3 passed` · evidence: docs/evidence/2026-12-24/start-a-research-job/R3.md
- [x] R4 — The PRD shall show the research question window with a typed question.
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-24/start-a-research-job/ui-research-question.png` → exit 0

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. R1 and R2 touch the
Rust shell and name their own `cargo test --lib` commands above; R3 and R4 touch the UI
and name their own Playwright and image commands above, and `shell/ui` must typecheck and
build.

## 4. Visual

![The research question window with a typed question](docs/evidence/2026-12-24/start-a-research-job/ui-research-question.png)

The shipping research question window at `?view=research` with a typed question, in the
dawn and night themes, captured with
`node shell/ui/scripts/capture-design-screens.mjs --only research-question`.

## 5. Out of scope

- Changing the sidecar's research pipeline, 12-step budget, fetch limits, citation guard
  or brief saving.
- Adding a text field to the non-activating result panel or changing its focus model.
- A global Research shortcut, a Settings toggle, or a question history.
- Running a research job without showing the result panel.

## 6. History

- 2026-12-24 — PRD written from QA issue #255, the `research_start` caller grep and the
  research-assistant R6 scope note; RFC-0026 written alongside it.
- 2026-12-24 — R1 landed: the tray installs one `Research…` row from `research::menu_entry()` that opens or focuses the decorated `?view=research` question window.
- 2026-12-24 — R2 landed: `research::apply_start` refuses a running job first, trims and validates the question, sends `research.start`, then hides the question window and shows the result panel only on success; `show_research`/`hide_research` are registered.
- 2026-12-24 — R3 landed: `?view=research` renders `ResearchWindow` with a focused `Question` field; submit and Enter call `research_start` with the trimmed question, blank input is refused in place, rejected starts keep the draft and show the shell sentence verbatim, and Esc/Cancel call `hide_research` without starting a job.
  - 2026-12-24 — R4 landed: the `research-question` capture group renders the shipping `ResearchWindow` with a typed question in the dawn and night themes into `docs/evidence/2026-12-24/start-a-research-job/ui-research-question.png`, embedded under `## 4. Visual`.
- 2026-12-24 — Review feedback: the implementation self-checks ignore the test module, the research slot is claimed at acceptance before the pump starts, a minimized window is unminimized before focus, the question field re-focuses on `tauri://focus`, Esc reuses `close`, the unused `show_research` command is removed, and the status line reflects R1–R4.
- 2026-12-24 — Northstar measured at 3/3: added `scripts/northstar/start-a-research-job.sh` so the PRD's Command runs on this Mac and counts the tray entry point (R1 Rust test), the submit/refuse/cancel window path (R2 Rust test plus the 3-playwright R3 spec), and the committed embedded question-window capture (R4).
