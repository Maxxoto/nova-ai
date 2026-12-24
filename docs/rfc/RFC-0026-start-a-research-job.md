# RFC-0026 — Start a research job from a tray menu item and a question window

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-0001](RFC-0001-desktop-companion.md) (Desktop Companion — the umbrella design for the desktop front door)
- **Relates to:** [RFC-0002](RFC-0002-platform-shell.md) (window and tray patterns) · [RFC-0007](RFC-0007-agent-brain.md) (the sidecar the command writes to) · `docs/prd/research-assistant.md` (the search key, 12-step budget, plan, citations, saved brief the job already has)
- **Covers (PRD):** [`docs/prd/start-a-research-job.md`](../prd/start-a-research-job.md)
- **Measured on:** macOS 26.0.1 (25A362), Apple M4 — this tree at `origin/stage` `ea68a17e`, `grep`/`cargo test --lib` and QA issue #255 on the `1687bb8` debug build
- **Milestone:** post-M3 — a refinement that makes the shipped research-assistant capability reachable from the desktop app

---

## 1. Summary

The research job is built and unreachable. The shell command exists and the sidecar runs
a 12-step researched brief, but no control in the app invokes it:

```
$ grep -rn "research_start" shell/ui/src shell/ui/tests | wc -l
       0
$ grep -rn "research" shell/src-tauri/src/tray.rs | wc -l
       0
```

`brain::research_start` is defined at `shell/src-tauri/src/brain.rs:116` and registered at
`shell/src-tauri/src/lib.rs:124`, yet `shell/ui/src` never calls it, the tray menu
(`shell/src-tauri/src/tray.rs:568-676`) has no Research row, and `App.tsx` has no
`?view=research` window (`shell/ui/src/App.tsx:339-377`). The PRD's own R6 evidence records
the hole: *"The user-facing trigger that starts a research job is not in R1–R8"*
(`docs/evidence/2026-12-10/research-assistant/R6.md:105-109`). QA issue #255 reproduced it
in the running app: no panel, tray, hotkey or Settings control starts a job.

The decision: the tray menu gains one `Research…` item that opens a focusable, ordinary
question window (`?view=research`). Submitting a non-empty question calls the existing
`research_start` command, which trims the text, sends `research.start` to the sidecar,
hides the question window and shows the result panel so the plan, steps and brief stream
there. A blank question is refused in place; a refused start keeps the window open with the
typed text and the shell's sentence. No new sidecar method, no new storage, and no change to
the panel's non-activating window.

## 2. Motivation

- **A shipped capability is dead code.** `research.start` plans, searches, fetches and
  checks citations (`docs/prd/research-assistant.md` R2–R7), but no surface can start it;
  a person pays for the feature's build and cannot use it.
- **The result panel cannot host a typed question.** The panel is deliberately
  non-activating (`shell/src-tauri/src/panel.rs:540-620` sets `NS_STYLE_NONACTIVATING` and
  floats without taking keyboard focus; QA #238 is about clicking it stealing focus). A
  text field inside it would fight the shell's own design and break the panel's promise.
  A separate ordinary window matches Settings, Timeline and Onboarding, which are
  decorated and focusable (`shell/src-tauri/src/settings.rs:997-1025`).
- **The tray is the always-present surface.** The app lives in the menu bar; its menu
  already opens Settings and Timeline and starts a meeting. A `Research…` row there is
  reachable without an open panel, a capture, or a microphone.
- **The shortest path from intent to a brief.** A typed question needs an input that can
  take keyboard focus, then the panel already knows how to show a running job and keep an
  aborted job's findings (`docs/prd/research-assistant.md` R6). Reusing both avoids a
  second progress view.

## 3. Scope

### In

1. `shell/src-tauri/src/research.rs`: the research window's label/title/url, `show`/`hide`
   helpers following the Settings/Timeline ordinary-window pattern, the tray entry pair,
   and a pure `start_effects(question, &BrainLink)` that trims and validates the question,
   forwards `research.start`, and returns the ordered shell effects.
2. One `Research…` tray menu item wired to `research::show`, declared through the same
   helper the gate test checks.
3. `brain::research_start` gains an injected `AppHandle` (no change to the webview
   arguments) and on success hides the question window and shows the result panel; on
   failure it returns the error and leaves the window untouched.
4. `show_research` / `hide_research` Tauri commands registered in `lib.rs`.
5. `shell/ui/src/components/research/ResearchWindow.tsx` and the `?view=research` route
   in `App.tsx`: focused question field, Submit (button or Enter), in-place blank refusal,
   shell-refusal message verbatim with the typed question kept, Esc/Cancel calls
   `hide_research` without starting a job.
6. A Playwright spec covering submit, blank refusal, Esc cancel and refused start, and a
   `research-question` capture group producing the question-window image in both themes.
7. Tests named in the PRD's gates, plus `scripts/northstar/start-a-research-job.sh`.

### Out

- **Changing the sidecar or its research pipeline** — `research.plan`, the 12-step
  budget, fetch limits, citation stripping and brief saving already ship and are unchanged.
- **Changing the result panel's behaviour or focus model** — the panel still does not take
  keyboard focus; only the question window does.
- **A global shortcut or a Settings toggle for research** — one discoverable entry point
  first; a shortcut binding is a separate decision if QA asks for it.
- **Research running without the panel** — progress still streams into the result panel;
  the shell only shows it when the job starts from the question window.
- **History/list of past questions** — the brief is already saved to memory and vault; a
  question history is a new feature with its own PRD.

## 4. Detailed Design

### 4.1 What the system does today

- `brain::research_start(brain, question)` rejects an empty question and calls
  `brain.send("research.start", json!({ "question": question }))`
  (`shell/src-tauri/src/brain.rs:116-121`). It neither hides any window nor shows the
  panel: the command is only reachable from a Tauri caller, and there are none.
- The supervisor routes a queued `research.start` to `stream_research`
  (`shell/src-tauri/src/supervisor.rs:484`, `:608-618`), which emits
  `panel:research_plan`, `panel:tool_step`, `panel:complete` / `panel:aborted`; the panel
  already renders all of them (`shell/ui/src/App.tsx:633-665`,
  `shell/ui/src/components/panel/AnswerStream.tsx:210-292`).
- `panel::show(app)` (`shell/src-tauri/src/panel.rs:627`) shows the already-built panel
  window; it is what an entry point must call for the stream to be visible.
- The tray waits for a click in `tray::install` (`shell/src-tauri/src/tray.rs:646-760`);
  fixed rows are `MenuItem::with_id(app, id, label, true, None)` and the handler matches
  `event.id().as_ref()` (`tray.rs:689-735`). There is no research row.
- `App.tsx` dispatches `?view=` to panel, onboarding, overlay, settings, timeline,
  meeting-prompt, meeting-indicator and capture-note (`App.tsx:339-377`); an unknown view
  falls through to the design board. There is no `research` view.

### 4.2 The decision

Add an ordinary, focusable **Research** question window opened from a tray row, and let
the existing `research_start` command apply the two effects — hide question window, show
result panel — after the sidecar accepts the job.

| Option | Cost | Why rejected |
| --- | --- | --- |
| Put a text field in the result panel | A focusable input inside a non-activating `NSPanel` (`panel.rs:540-620`) | Clicking it would either not type or make the panel steal keyboard focus from the app underneath — the behaviour QA #238 reports as a bug and RFC-0002's panel design forbids |
| Add a Settings tab/row that starts a job | A Settings window with a question field and a "run" button, plus a dedicated tab | Settings is where preferences are saved; a question is not a preference, and it puts the common path two clicks deeper (tray → Settings → tab → type) |
| Add a global shortcut that opens the window | Another registered shortcut and a `Settings` field for it | More surface (validation, conflicts, onboarding copy) than one typo-free entry point needs; a shortcut can be added later without changing this window |
| Have `research_start` emit an event the panel listens for instead of showing it | Panel stays hidden unless the person happened to open it | The stream would run unseen; the one action meant to show the job would look like nothing happened |
| Start the job straight from the tray click with no question | Zero clicks to open, but no question | A research job needs a question; the sidecar already refuses an empty one (`brain.rs:117-119`) |
| Write the job in the shell/Rust | A second planner/search loop | The pipeline, budget and citation guard live in the sidecar; a shell loop would duplicate and drift from `research-assistant` |

**Window behaviour.** `research::show(app)` reuses the Settings window pattern
(`settings.rs:997-1025`): if the `research` window exists, `show()` and `set_focus()`;
otherwise build a decorated, resizable, not-always-on-top window titled
`Ruoxi — Research` at `index.html?view=research`, sized for a question (about 560×240),
centred. The window is ordinary — it may take keyboard focus, unlike the result panel.

**Submit path.** The question window invokes `research_start { question }`. In the shell,
`brain::research_start` takes the injected `AppHandle` and calls
`research::apply_start(&app, &brain, &question)`:

1. `apply_start` checks `supervisor::research_is_active()`; while a research job is
   streaming it returns `Err("a research job is already running")` without touching the
   brain, so a question submitted from a reopened tray window cannot queue a second job
   over the first job's panel progress;
2. `start_effects` trims the question; empty/whitespace returns
   `Err("a research job needs a question")` without touching the brain;
3. otherwise `brain.send("research.start", json!({ "question": trimmed }))` — the existing
   command's validation message and method string stay identical;
4. on `Ok`, apply the returned effects in order: `HideQuestionWindow`, then `ShowPanel`
   (hide the `research` window if it exists, then `panel::show(&app)`).

On any error the window is not hidden and the panel is not shown; the command returns the
`Err` string, which the question window displays verbatim.

**UI.** `ResearchWindow` is a form:
- a `<textarea>` labelled `Question` (auto-focused on mount), placeholder
  `What do you want to research?`;
- a `Start research` submit button (disabled while a request is in flight), with the
  in-flight guard in the submit handler itself so Enter cannot fire `research_start`
  twice while a request is pending;
- a `Cancel` button, and Esc anywhere in the window, clear the question field and any
  alert, then call `hide_research` and never `research_start`, so reopening the window
  from the tray starts blank;
- Enter submits (Shift+Enter keeps a newline in the textarea); whitespace-only input sets
  a `role="alert"` message `Type a question to research.` and invokes nothing;
- on success the field is cleared; on a rejected promise (`brain offline`, sidecar
  refusal, a job already running) the alert shows the refusal sentence verbatim and the
  typed question stays in the field so the person can retry without retyping.

### 4.3 Measurement protocol

The northstar counts working end-to-end outcomes, not file existence: one Rust leg
(`cargo test --lib`) carrying the R1 tray gate test and the R2 start-effects gate test
(which asserts blank/offline refusal as well as the ordered effects), one Playwright leg
(`shell/ui/tests/research-window.spec.ts`) carrying the two R3 gate tests — `submits a
typed question, shows the panel and keeps the text on shell refusal` and `refuses blank
input and closes on Esc without starting a job` — and one image leg for the committed
question-window capture embedded in the PRD. The exact command is
`bash scripts/northstar/start-a-research-job.sh`; the target is 3 and the script exits 0
only at 3.

### 4.4 Packaging

Nothing new ships: no crate, no bundled asset, no dependency. The question window uses
the existing bundled `index.html` and the existing Tauri window config; the Playwright
spec runs against the existing `vite preview` build.

### 4.5 Rollback

Remove the tray item, the `research` module and the `?view=research` route (a revert of the
single feature commit). There is no persisted setting, migration or sidecar change, so the
app returns to the pre-change state with `research_start` still present for future
callers. The `research` window label leaves no saved state; unloading the app closes it.

## 5. Interfaces and data structures

- `shell/src-tauri/src/research.rs` (new):
  - `pub const WINDOW_LABEL: &str = "research";`
  - `pub const MENU_ID: &str = "research";`
  - `pub const MENU_LABEL: &str = "Research…";`
  - `pub const WINDOW_TITLE: &str = "Ruoxi — Research";`
  - `pub const QUESTION_VIEW: &str = "index.html?view=research";`
  - `pub fn menu_entry() -> (&'static str, &'static str)` — returns `(MENU_ID, MENU_LABEL)`
    and is what `tray::install` passes to `MenuItem::with_id`, so the test pins the item
    the tray installs;
  - `pub fn show(app: &tauri::AppHandle)` / `pub fn hide(app: &tauri::AppHandle)`;
  - `pub enum StartEffect { HideQuestionWindow, ShowPanel }`;
  - `pub fn start_effects(question: &str, brain: &BrainLink) -> Result<Vec<StartEffect>, String>`;
  - `pub fn apply_start(app: &tauri::AppHandle, brain: &BrainLink, question: &str) -> Result<(), String>`;
  - Tauri commands `show_research(app)` and `hide_research(app)`.
- `shell/src-tauri/src/brain.rs`: `research_start` signature gains
  `app: tauri::AppHandle` and delegates to `research::apply_start`; webview payload stays
  `{ question: String }`.
- `shell/src-tauri/src/lib.rs`: register `research::show_research` and
  `research::hide_research` beside `brain::research_start` (`lib.rs:124`).
- `shell/src-tauri/src/tray.rs`: one `MenuItem` created from `research::menu_entry()` and
  inserted beside `Show Result Panel`; handler arm `crate::research::MENU_ID => crate::research::show(app)`.
- `shell/ui/src/App.tsx`: `?view=research` dispatch; renders `ResearchWindow`.
- `shell/ui/src/components/research/ResearchWindow.tsx`: `invokeTauriAsync("research_start",
  { question })`, `invokeTauriAsync("hide_research")`; `role="alert"` refusal; accessible
  labels `Question`, `Start research`, `Cancel`.
- `shell/ui/scripts/capture-design-screens.mjs`: new group `research-question` writing
  `ui-research-question.png` (dawn + night tiles) from the shipping window at
  `?view=research` with a seeded question.
- `shell/ui/tests/research-window.spec.ts`: the two R3 gate tests named in §4.3 —
  `submits a typed question, shows the panel and keeps the text on shell refusal` and
  `refuses blank input and closes on Esc without starting a job`.

## 6. Risks and failure modes

| Risk | How it shows up | Mitigation |
| --- | --- | --- |
| Brain is offline or the window closes while a job is already queued | `research_start` rejects with `brain offline`; a click seems to do nothing if the error is swallowed | The window stays open, shows the shell sentence verbatim in a `role="alert"`, and keeps the typed question; the Playwright spec and the Rust blank/offline leg both assert the refusal path |
| The result panel steals focus or a question field lands in the non-activating panel | Typing goes nowhere or clicking the panel activates Ruoxi (QA #238) | The question lives in its own ordinary decorated window; the panel is untouched and `NS_STYLE_NONACTIVATING` stays as is |
| A blank or whitespace question spends a 12-step budget | An empty research brief or an error banner in the panel | Both the UI (`Type a question to research.`) and the Rust `start_effects` reject trimmed-empty input before `brain.send`; tests assert `research_start` is not invoked |
| Two submits or a reopened window start two jobs | Two `research.start` requests queue and the first progress is overwritten | The submit button is disabled and the submit handler ignores Enter while a request is pending; after success the window hides and the field clears; if the tray reopens the window while a job streams, `apply_start` sees `supervisor::research_is_active()` and refuses with `a research job is already running`, keeping the window open and the first job's progress intact |
| The window is already open when the tray row is clicked again | A second duplicate window or a lost in-progress question | `show` focuses the existing `research` window instead of building another, as Settings and Timeline do |
| The tray item is present but the window URL is wrong or the panel never shows | Clicking Research opens nothing, or the job runs invisible | The Rust leg pins the tray pair and the ordered start effects; the Playwright leg drives the production `?view=research` route; the image leg proves the window renders |

## 7. Open questions

None blocking. Whether a global shortcut should open the question window is left to a
later PRD if QA finds the tray step friction.

## 8. Dependencies

| Dependency | Kind | Version or pin | Why |
| --- | --- | --- | --- |
| Tauri window builder | external crate | existing `tauri = "2"` | Opens the ordinary question window, already used by Settings and Timeline |
| Sidecar `research.start` | internal | shipped (`research-assistant` R2–R7) | Plans, searches, fetches and cites the brief; unchanged |
| Playwright | existing devDependency | `@playwright/test 1.62.1` | Drives the shipped UI through the invoke boundary in the gate |
| `docs/prd/research-assistant.md` | RFC-linked PRD | shipped | Owns the research pipeline and panel states this PRD reuses |

## 9. Acceptance mapping

| RFC section | Decision | PRD requirement | Gate |
| --- | --- | --- | --- |
| §4.2 tray entry | A `Research…` tray item built from `research::menu_entry()` opens/focuses the question window | `R1` | `cd shell/src-tauri && cargo test --lib the_tray_offers_a_research_entry_point` → `1 passed` |
| §4.2 submit path | Trimmed question forwards `research.start`, hides the question window and shows the panel; blank and offline are refused without hiding | `R2` | `cd shell/src-tauri && cargo test --lib starting_research_hides_the_question_window_and_shows_the_panel` → `1 passed` |
| §4.2 UI and refusal | Focused question window submits, refuses blank in place, Esc cancels, and a refused start keeps the typed question and shows the sentence | `R3` | `pnpm --dir shell/ui exec playwright test tests/research-window.spec.ts` → `2 passed` |
| §4.3 measurement | The question window is visible in the committed capture embedded in the PRD | `R4` | `test -s docs/evidence/2026-12-24/start-a-research-job/ui-research-question.png` → exit 0 |

## 10. Milestone alignment

Post-M3 refinement, after `research-assistant` (#85) and its northstar are shipped. It
unblocks any later research work (shortcut, history, follow-up questions) by giving the
feature its missing front door; it runs before any new adjacent research scope.

## 11. Changelog

- 2026-12-24 — RFC written from QA issue #255, the `research_start` caller grep and the
  research-assistant R6 scope note.
