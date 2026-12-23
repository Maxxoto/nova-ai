---
feature: research-entry-point
branch: feat/research-entry-point
base: stage
rfc: docs/rfc/RFC-0020-research-entry-point.md
surface: ui
visual: true
order: 220
depends: []
---

# Start a research job from the app

- **Owner:** Maxxoto
- **Status:** Proposed — awaiting review
- **Refs:** QA bug #255 · `shell/src-tauri/src/lib.rs:118` (`research_start` registered) ·
  `shell/src-tauri/src/brain.rs:116-121` (validates the question and sends
  `research.start`) · `shell/src-tauri/src/tray.rs:520-625` (tray menu has no Research item) ·
  `shell/ui/src/App.tsx:582-631` (panel listens for research events) ·
  `shell/ui/src/components/models/ModelRows.tsx:1342` (Settings promises a research job can
  search the web) · `docs/evidence/2026-12-10/research-assistant/R6.md` (notes the
  user-facing trigger is not in R1–R8)

## 1. Problem

The desktop app builds a research job that no user can start. The Tauri command
`research_start` is registered (`shell/src-tauri/src/lib.rs:118`), validates a question and
sends `research.start` to the sidecar (`shell/src-tauri/src/brain.rs:116-121`), and the
panel already listens for the job's plan, steps, brief and abort
(`shell/ui/src/App.tsx:582-631`). But an actual search of the UI source finds no caller:

```text
$ grep -rn "research_start\|research\.start" shell/ui/src
(no output, exit 1)
```

The tray menu installs Show Result Panel, Capture Region, Capture Window, Capture Whole
Screen, Start Meeting, Timeline, Pause Captures, Offline Mode, Settings… and Quit Ruoxi
(`shell/src-tauri/src/tray.rs:520-625`), with no Research item. The result panel only has
voice push-to-talk (`shell/ui/src/components/panel/AnswerStream.tsx:160-168`). Meanwhile
Settings → Models tells the user "a research job can search the web"
(`shell/ui/src/components/models/ModelRows.tsx:1342`), and the feature's own R6 evidence
notes that the user-facing trigger "is not in R1–R8".

Cost: a user who saves a search key and expects to research has no control that starts a
job; they leave for a browser, the job's citation guard and saved brief are unreachable, and
the R6 progress path can only be seen through dev-QA query parameters. The QA lane filed
this as bug #255.

## 2. Solution

Add one explicit entry point to the existing research job: a **Research…** item in the tray
and a **Research…** button in the result panel. Either opens the panel in full mode with a
labelled question composer focused. Submitting a non-empty, trimmed question invokes the
existing `research_start({question})` command; only after the shell accepts the start does
the panel clear the previous answer and research state, then stream the job's plan, steps
and brief through the existing events. An empty question is refused inline without sending
anything, a shell refusal keeps the typed question and shows its sentence, and a finished
or aborted job offers **New research**.

While a research job is running, both **Research…** entries — the tray item and the panel
control — are disabled, so the composer cannot open over a running job and a second job
cannot start; the submit control is also disabled while the invoke is pending. Because the
composer never opens over a running job, Esc in an open composer always closes only the
composer; Esc with the composer closed and a job running keeps the existing
abort-with-findings behaviour.

The offline brain link and the sidecar's Offline Mode are two different refusals. With the
brain link offline, `research_start` returns `brain offline` before any job exists
(`shell/src-tauri/src/brain.rs:51-54`, `:116-121`), so the composer stays open with the typed
question and enters no job state. With the link online but the sidecar's Offline Mode on,
the existing job still starts without web tools (`src/app/interfaces/sidecar/server.py:457-464`)
and the panel renders the brief or refusal the sidecar returns, including the citation
guard's unsourced-brief sentence, without faking citations.

| Rejected | Reason |
| --- | --- |
| Voice-only research mode on push-to-talk | Research questions are long and quoted; speaking them into a floating panel is slower and mixes the 12-step job with the 3-step voice ask path |
| Entry only in Settings beside the search key | Hides the start behind another tab and adds steps; the user is in the panel or tray when they want to research |
| A separate research window | The panel already renders the plan, steps, brief and abort; a second window duplicates its placement and lifecycle |
| Auto-start on long PTT or raise the ask's 3-step limit | Silently spends a longer paid run or collapses the ask latency budget that `research-assistant` deliberately separated |
| A new sidecar method or budget | The command, job and panel event stream already exist; only the user-facing start is missing |

## Northstar

- **Metric:** Count of the feature's six working guarantees that hold on this Mac: the tray menu installs **Research…**, routes it to the panel composer while idle and disables it during a run, the panel control opens a labelled composer and focuses the field (disabled during a run), an empty question is refused inline and sends no command, a non-empty question invokes `research_start` with the trimmed text and clears the prior answer only after the shell accepts, a shell refusal keeps the question and shows its sentence, and the visual evidence image shows the composer and a running job in both themes
- **Command:** `bash scripts/northstar/research-entry-point.sh` → one number on stdout, exit 0 only when the count equals the target (each cargo leg requires the exact test name in `cargo test --lib -- --list` and `1 passed; 0 failed` in its run output, each Playwright leg requires its named test to pass with the focus and prior-answer-clearing assertions named in R2 and R3 included, and the image leg requires the PNG and its PRD reference)
- **Target:** 6
- **Last measured:** 6 — 2026-12-24

## 3. Requirements

- [x] R1 — When no research job is running and the user chooses **Research…** in the tray menu, the app shall open the result panel in full mode and tell the panel to show its research composer, without starting a job; while a research job is running, the tray **Research…** item shall be disabled.
  - Serves: "the tray menu has no Research item and the job cannot be reached from the app".
  - Gate: `cd shell/src-tauri && cargo test --lib research_menu_item_opens_the_panel_composer` → `1 passed`
  - evidence: docs/evidence/2026-12-24/research-entry-point/R1.md
- [x] R2 — When no research job is running and the user chooses **Research…** in the result panel, the panel shall show a focused, labelled research question composer with **Start research** and **Cancel**; an empty or whitespace-only question shall show an inline refusal and send no command; Esc shall close the composer without starting a job; while a research job is running, the panel **Research…** control shall be disabled and Esc with the composer closed shall keep the abort-with-findings behaviour. The named Playwright test shall assert that the question field has keyboard focus.
  - Serves: "no user-facing control starts a research job".
  - Gate: `pnpm --dir shell/ui exec playwright test tests/research-entry.spec.ts --grep "opens the composer and refuses an empty question"` → `1 passed`
  - evidence: docs/evidence/2026-12-24/research-entry-point/R2.md
- [x] R3 — When the shell accepts a non-empty, trimmed question, the panel shall call `research_start` with the trimmed question, clear the previous answer and research state only after the shell accepts the start, disable the composer while the invoke is pending, and render the job's plan and step from the existing research events; the named Playwright test shall assert the trimmed question and the cleared prior answer.
  - Serves: "a research job must stream its plan and steps from a real user action".
  - Gate: `pnpm --dir shell/ui exec playwright test tests/research-entry.spec.ts --grep "submits the trimmed question and enters the job"` → `1 passed`
  - evidence: docs/evidence/2026-12-24/research-entry-point/R3.md
- [x] R4 — When `research_start` refuses the start (including `brain offline` from the offline link), the panel shall keep the typed question and show the shell's sentence without entering a job state; a job that starts while the sidecar's Offline Mode is on shall render the brief or refusal the sidecar returns without faking citations; after a finished or aborted job, **New research** shall reopen the composer.
  - Serves: "a refused start must not look like a running job or lose the question".
  - Gate: `pnpm --dir shell/ui exec playwright test tests/research-entry.spec.ts --grep "keeps the question on refusal and offers New research"` → `1 passed`
  - evidence: docs/evidence/2026-12-24/research-entry-point/R4.md
- [x] R5 — The PRD shall show the research composer and a running research job in the dawn and night themes.
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-24/research-entry-point/ui-research-entry.png` → exit 0
  - evidence: docs/evidence/2026-12-24/research-entry-point/R5.md
- [x] R6 — The feature's northstar check shall exist and print one number on stdout for the six working guarantees, exiting 0 only at the target.
  - Serves: a feature that cannot be measured cannot prove the user can start a job.
  - Gate: `bash scripts/northstar/research-entry-point.sh` → `6`
  - evidence: docs/evidence/2026-12-24/research-entry-point/R6.md

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. R1 and R5 touch
Rust/UI and name their own build commands above as well.

## 4. Visual

![The research composer and a running research job in the panel](docs/evidence/2026-12-24/research-entry-point/ui-research-entry.png)

The panel with the focused **Research…** composer (empty-state refusal visible in the night
tile) and a running job showing its plan and `Step N of 12`, in the dawn and night themes.
Captured from the shipping `ResultPanel` with
`node shell/ui/scripts/capture-design-screens.mjs --only research-entry`.

## 5. Out of scope

- A global hotkey or tray submenu for research.
- A separate research window, saved research history, or a research toggle in Settings.
- A typed ordinary ask composer; this starts a research job only.
- Changing the sidecar research job's 12-step budget, citation guard, offline rules or
  saved-brief format.
- CLI or Telegram research entry points.

## 6. History

- 2026-12-24 — PRD written from QA bug #255 and the zero-caller grep over `shell/ui/src`.
- 2026-12-24 — Review refinements: disabled entries while a job runs plus Esc precedence, the offline-link versus Offline-Mode distinction, R3 clearing only after the shell accepts, corrected citations, and explicit focus/clearing assertions in the named Playwright tests.
- 2026-12-24 — R6: added `scripts/northstar/research-entry-point.sh` for the six working guarantees and its evidence.
- 2026-12-24 — R1 implemented: tray Research… item opens the full panel and emits `panel:research_compose` without starting a job, and disables itself while a research job runs.
- 2026-12-24 — R2 implemented: panel Research… control opens a focused, labelled composer with Start research/Cancel, refuses an empty question inline with no command, closes on Esc, and disables itself while a research job runs.
- 2026-12-24 — R3 implemented: submit sends the trimmed question to `research_start`, disables the composer while pending, clears the prior answer and research state only after the shell accepts, and renders the plan and step events.
- 2026-12-24 — R4 implemented: a refused `research_start` keeps the typed question and shows the shell's sentence without entering a job state; the offline-mode brief renders verbatim; a finished or aborted research job offers **New research** to reopen the focused composer.
- 2026-12-24 — R5 implemented: the `research-entry` capture group renders the focused composer (with its empty-question refusal) and a running job's plan and step in the dawn and night themes, and the committed image is embedded under `## Visual`.
- 2026-12-24 — Measured the northstar: 6/6 working guarantees hold (`docs/evidence/2026-12-24/research-entry-point/northstar.md`).
