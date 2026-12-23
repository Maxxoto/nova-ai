# RFC-0020 — A visible entry point for a research job

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-0001](RFC-0001-desktop-companion.md) (Ruoxi desktop companion)
- **Relates to:** [RFC-0007](RFC-0007-agent-brain.md) (the brain sidecar and its tool budget) · [RFC-0009](RFC-0009-privacy-offline.md) (offline mode and local-first data)
- **Covers (PRD):** [`docs/prd/research-entry-point.md`](../prd/research-entry-point.md)
- **Measured on:** macOS 26.0.1, Apple M4, debug shell build from `origin/stage`
- **Milestone:** post-M3 — makes the shipped `research-assistant` job reachable from the app

---

## 1. Summary

The research job is built and has no way to start from the app. The shell registers
`research_start` (`shell/src-tauri/src/lib.rs:118`, `shell/src-tauri/src/brain.rs:116-121`)
and the panel listens for a research job's plan, steps and brief
(`shell/ui/src/App.tsx:582-631`), but no UI element invokes it:

```text
$ grep -rn "research_start\|research\.start" shell/ui/src
(no output, exit 1)
```

The tray menu has no Research item (`shell/src-tauri/src/tray.rs:520-625`), and the result
panel only offers voice push-to-talk (`shell/ui/src/components/panel/AnswerStream.tsx:160-168`)
while Settings → Models promises "a research job can search the web"
(`shell/ui/src/components/models/ModelRows.tsx:1342`). The QA lane filed this as bug #255.

**The decision:** add one explicit entry point to the existing research job — a **Research…**
item in the tray and a **Research…** button in the result panel. Either opens the result
panel in full mode with a focused, labelled question composer. Submitting a non-empty
question calls the existing `research_start({question})` command and the existing
`panel:research_plan` / `panel:tool_step` / `panel:token` / `panel:complete` /
`panel:aborted` stream renders the job. No new sidecar method, no new budget, and no second
research implementation.

## 2. Motivation

- A user who saved a Brave Search key in Settings and reads "a research job can search the
  web" has no control to start one; the capability is dead code from the app's point of
  view. They leave for a browser and lose the citation guard the sidecar already owns.
- The R6 progress path (plan, `Step N of 12`, Esc keeps findings) cannot be exercised by a
  user, only by the dev-QA query parameters, so the feature's own visual evidence does not
  prove that a person can reach it.
- The shell already has `research_start` and the panel already renders a research job; the
  cost is one deliberate entry surface, not a new backend.

## 3. Scope

### In

1. A tray item **Research…** that opens the result panel in full mode and asks the panel to
   show the research composer.
2. A **Research…** control in the result panel that opens an inline question composer with a
   labelled text field, a **Start research** submit control and a **Cancel** control.
3. Submitting a non-empty, trimmed question calls `research_start({question})`, clears the
   previous answer and research state only after the shell accepts the start, and enters
   the existing research stream; an empty or whitespace-only question is refused inline
   and sends nothing.
4. A refusal from the shell (for example `brain offline`) keeps the composer open with the
   typed question and shows the shell's sentence; a successful or aborted job offers
   **New research** to reopen the composer.
5. While a research job is running, the tray **Research…** item and the panel **Research…**
   control are disabled so the composer cannot open over the running job and no second
   job starts; the submit control is disabled while the invoke is pending.
6. Esc in an open composer closes the composer without starting or aborting a job; with
   the composer closed and a job running, Esc keeps the existing abort-with-findings
   behaviour.
7. A `research-entry` capture group and image showing the composer and a running job in the
   dawn and night themes, plus the northstar verification script.

### Out

- A new sidecar research method, changed step budget or changed citation rules (owned by
  `research-assistant` and RFC-0007).
- A global hotkey for research, a separate research window, saved research history, or a
  research toggle in Settings. The tray item and panel control are the one entry point;
  keyboard focus is deliberately taken only while the composer is open.
- Typed ordinary asks or a general text composer. This slice starts a research job only.
- Running a research job from the CLI or Telegram daemon (out of the desktop scope).

## 4. Detailed Design

### 4.1 What the system does today

`brain::research_start` validates a non-empty question and sends `research.start` to the
sidecar (`shell/src-tauri/src/brain.rs:116-121`); the supervisor pumps the response stream
into panel events (`shell/src-tauri/src/supervisor.rs:442`, `:561-670`); `App.tsx` listens
and updates `liveResearch`, `liveAnswer` and `liveState` (`shell/ui/src/App.tsx:582-631`).
`ResultPanel` already renders the plan, step caption, brief and aborted state
(`AnswerStream.tsx:200-283`). But `shell/ui/src` contains no caller of `research_start`,
and the tray menu (`tray.rs:520-625`) has no item that shows the panel for research.

### 4.2 The decision

One entry surface with two equivalent doors: the tray item and the panel button both ask the
panel to open its research composer. The composer is local UI state in the panel; it calls
the existing Tauri command `research_start` on submit and nothing else. The tray route opens
the panel in full `panel` mode and emits a `panel:research_compose` event; the panel listens
for it, leaves mini mode if needed, and focuses the question field.

While a research job is running, both doors are disabled (the tray item and the panel
control), and the submit control is disabled while the invoke is pending, so a second job
cannot start and the composer cannot open over a running job. Esc precedence is therefore
clean: an open composer consumes Esc to close itself without starting or aborting a job;
once the composer is closed, Esc while a job runs keeps the existing abort-with-findings
path through `session.abort`.

| Option | Cost | Why rejected |
| --- | --- | --- |
| Add a research mode to push-to-talk voice | No text field | A research question is long and quoted ("compare X and Y this year"); speaking it into a floating panel is slower and error-prone, and voice already owns the 3-step ask path |
| Put the entry only in Settings → Models beside the search key | No extra window | The user is in the panel, not Settings, when they want to research; hiding the start behind a tab adds a step and does not make the tray entry discoverable |
| Show a separate research window | New window lifecycle and single-instance rules | The result panel already renders the plan, steps, brief and abort state; a second window duplicates its lifecycle and loses the saved panel placement |
| Auto-start a research job on PTT when the question is long | No explicit control | The user cannot see or choose the 12-step budget; a question would silently spend a longer, paid run |
| Raise the ask's 3-step limit instead | No new UI | Rejected by `research-assistant`: the ask latency budget and the research budget are two products, not one ceiling |

### 4.3 Measurement protocol

The feature's working outcome is the number of the six entry-point guarantees that hold on
this Mac: (1) the tray menu installs **Research…** and routes it to the panel composer,
(2) the panel control opens a labelled composer and focuses the field, (3) an empty question
is refused inline and sends no command, (4) a non-empty question invokes `research_start`
with the trimmed text and clears the prior answer, (5) a shell refusal keeps the question
and shows its sentence, and (6) the visual evidence image exists with the composer and a
running job in both themes. `bash scripts/northstar/research-entry-point.sh` prints that
count on stdout and exits 0 only at the target of 6. Each cargo leg requires the exact test
name and `1 passed; 0 failed` in output; each Playwright leg requires its named test to
pass with the focus and prior-answer-clearing assertions named in the PRD's R2 and R3, not
only the surrounding flow; the image leg requires the PNG to exist and be referenced by the
PRD. Run on this Mac against the committed tree; target is 6/6.

### 4.4 Packaging

No new runtime dependency, model or service. The change is React/TypeScript in
`shell/ui/src` (already bundled by Vite) plus Rust glue in `shell/src-tauri/src/tray.rs`
and `shell/src-tauri/src/panel.rs` using existing Tauri event APIs. `research_start`
already exists; the only shipped assets are the existing panel bundle and the evidence PNG
under `docs/evidence/`.

### 4.5 Rollback

Remove the tray menu item and the panel **Research…** control; the existing `research_start`
command and supervisor event pump stay as they are, so no sidecar or data migration is
needed. The composer has no persisted state, and research jobs/saved briefs are unchanged.
Reverting the two UI entry points returns the app to §4.1 exactly.

## 5. Interfaces and data structures

- Tray menu item id `start_research`, label `Research…`, opened as a full panel and emitting
  `panel:research_compose` with an empty payload.
- `panel:research_compose` — Tauri event from shell to the panel webview; the panel opens
  the composer and focuses its question field.
- `research_start` — existing Tauri command `{ question: string }`; unchanged contract and
  refusal for empty questions.
- Panel UI labels/roles: button `Research…`; composer region labelled `Start a research
  job`; text field `Research question`; submit button `Start research`; cancel button
  `Cancel`; inline refusal `role="alert"`; control `New research` after a finished or
  aborted job.
- `?research_compose=open` dev-QA parameter (browser capture harness only) and capture group
  `research-entry` in `shell/ui/scripts/capture-design-screens.mjs`.
- `scripts/northstar/research-entry-point.sh` — prints the northstar count.

## 6. Risks and failure modes

| Risk | How it shows up | Mitigation |
| --- | --- | --- |
| Composer steals keyboard focus from the target app | User loses focus in TextEdit after clicking the panel | The panel takes focus only when the composer is explicitly opened; closing or submitting returns the panel to its non-activating state; the write path's R9 focus rule is untouched |
| A second start while a job is running | Two `research.start` requests and two budgets, or two event streams interleaving in the panel | Disable the tray **Research…** item and the panel **Research…** control while a job is running, and disable the submit control while the invoke is pending; ignore a second submit until it settles. The shell still refuses an empty question |
| An open composer collides with Esc on a running job | Esc closes the composer and aborts the job, or aborts the job while the user is editing the question | The entries are disabled during a run so the composer does not open over it; Esc in an open composer closes only the composer, and with the composer closed Esc keeps the abort-with-findings path |
| The tray click arrives while the panel is hidden or in mini mode | Composer opens off-screen or in the 44 px mark | The tray route calls the panel's full-mode show first, then emits `panel:research_compose`; the panel switches out of mini mode on that event |
| A refusal is swallowed and looks like a start | Spinner or stale answer with no job running | Keep the composer open with the typed question and show the shell's sentence in `role="alert"`; no job state is set on rejection |
| Previous answer stays under the new job | User sees the old answer beside the new plan | Clear `liveAnswer`, `liveRefs`, `liveContextRow`, `liveTranscript` and prior `liveResearch` only after the shell accepts the start |
| The brain link is offline (`BrainLink::is_online()` false) | `research_start` returns `Err("brain offline")` before the sidecar sees `research.start` (`brain.rs:51-54`, `:116-121`) | Keep the composer open with the typed question and show the shell sentence in `role="alert"`; no job state is set |
| Sidecar Offline Mode is on while the link is online | The job starts, the tool registry registers no web tools (`server.py:457-464`), and with no Brave key `web_search` returns its configured-error string (`web.py:273-274`); the citation guard may return its unsourced-brief sentence | The existing sidecar/offline behaviour is unchanged; the composer renders the job and the brief or refusal the sidecar returns, and never fakes a sourced brief |
| The visual capture fakes the composer | Reviewer cannot see the shipping control | Capture from the real `ResultPanel` through the dev-QA parameter, like the existing `research` group; the image includes dawn and night |

## 7. Open questions

None blocking. Whether to add a global hotkey for research is deferred; the tray item and
panel control are enough to make the job reachable and can be measured first.

## 8. Dependencies

| Dependency | Kind | Version or pin | Why |
| --- | --- | --- | --- |
| `research-assistant` shell command and sidecar job | existing feature | `brain::research_start` and `panel:research_*` events on `stage` | The entry point calls this job; no new sidecar method |
| Tauri event and menu APIs | existing crate | `shell/src-tauri/Cargo.toml` | Tray item and `panel:research_compose` event |
| Playwright + Vite UI harness | existing dev dependency | `shell/ui/package.json` | Composer and refusal tests plus the capture group |

## 9. Acceptance mapping

| RFC section | Decision | PRD requirement | Gate |
| --- | --- | --- | --- |
| §4.2, §5 | Tray **Research…** opens the panel and emits the composer event | `R1` | `cd shell/src-tauri && cargo test --lib research_menu_item_opens_the_panel_composer` → `1 passed` |
| §3, §4.2, §6 | Entries disable during a run and Esc in an open composer closes only the composer | `R1`, `R2` | `cargo test --lib research_menu_item_opens_the_panel_composer` → `1 passed`; `pnpm --dir shell/ui exec playwright test tests/research-entry.spec.ts --grep "opens the composer and refuses an empty question"` → `1 passed` |
| §4.2, §5 | Panel **Research…** opens a labelled focused composer and refuses empty input | `R2` | `pnpm --dir shell/ui exec playwright test tests/research-entry.spec.ts --grep "opens the composer and refuses an empty question"` → `1 passed` |
| §4.2, §5 | Submit sends the trimmed question to `research_start`, clears the prior answer and enters the stream | `R3` | `pnpm --dir shell/ui exec playwright test tests/research-entry.spec.ts --grep "submits the trimmed question and enters the job"` → `1 passed` |
| §4.2, §6 | Shell refusal keeps the question and shows its sentence; New research reopens after a job | `R4` | `pnpm --dir shell/ui exec playwright test tests/research-entry.spec.ts --grep "keeps the question on refusal and offers New research"` → `1 passed` |
| §4.3, §6 | Visual evidence of composer and running job | `R5` | `test -s docs/evidence/2026-12-24/research-entry-point/ui-research-entry.png` → exit 0 |
| §4.3 | Northstar verification script prints the working-guarantee count | `R6` | `bash scripts/northstar/research-entry-point.sh` → `6` |

## 10. Milestone alignment

post-M3 refinement of the shipped `research-assistant` feature: it removes the dead-code
gap reported in QA bug #255 without widening the product, adding a dependency or changing
the research job's budget or privacy rules.

## 11. Changelog

- 2026-12-24 — RFC written from QA bug #255, the zero-caller grep over `shell/ui/src`, the
  existing `research_start` command and the panel research event listeners. Decision:
  tray + panel Research… controls opening a focused composer that calls the existing job.
- 2026-12-24 — Review refinements: entries disabled during a run, Esc precedence, the
  offline-link versus Offline-Mode behaviour, R3 clearing order, corrected citation ranges
  and explicit focus/clearing assertions in the named Playwright tests.
