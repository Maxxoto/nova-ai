# Next iteration: make the answer act, not just appear

- **Owner:** Maxxoto
- **Date:** 2026-12-09
- **Question:** what does an engineer lose today when using Ruoxi, and which one
  feature removes the most of that loss per week of build?
- **Verdict:** the answer arrives in a panel and the engineer retypes it into the
  tool that needed it. Insert-in-place (a write path from the panel into the app
  the capture came from) is the highest-value unbuilt capability, and the shell
  already holds every permission and identifier it needs.

## Method

- Web research through the Tavily MCP (7 query families: developer-productivity
  friction surveys, screen-aware assistants, insert-in-place text tools,
  context-switch cost, AI bug triage, AI code review, ambient agents).
- Repo recon over `README.md`, `docs/rfc/`, `docs/prd/`, `shell/src-tauri/src/`,
  `src/app/**` (recon report, 2026-12-09).

## 1. What the market actually reports

**AI made writing code faster and left the friction in place.** Atlassian's
*State of Developer Experience Report 2026* (20 Oct 2026, n > 1,500):

- 87% of developers say AI helps them work faster.
- **Only 28%** say they experience noticeably less friction day-to-day.
- 80% say they deliver more without longer hours.
- ~50% say they spend too much time finding information and attending meetings;
  **45% point at context switching**.

([summary](https://www.miyagami.com/resources/news/ai-speeds-up-developers-but-friction-remains-atlassian))

**The switch itself is the expensive part.** 9.5 minutes to regain a productive
workflow after toggling apps (Qatalog/Cornell); 23 min 15 s to return to a task
after an interruption (Gloria Mark, UC Irvine); **15–30 minutes of lost coding
time per context switch for developers specifically** (Jellyfish). Ruoxi's whole
premise — answer beside the work, not in another window — is aimed at exactly
this number.

**The pattern that wins is "result typed back in place".** The tools that lead
their categories in 2026 are the ones that end in the target app rather than in a
chat log. KeyShift, the leading Windows assistant, sells one line: *"The result
is typed back in place, so there is no copy and paste."* Microsoft's free
PowerToys ships Advanced Paste for the same reason. Neither has capture context;
Ruoxi has capture context and no write path.

**Ambient beats chat when nobody is waiting.** LangChain's ambient-agent framing
(Jan 2025) is now standard practice: chat "creates unnecessary interaction
overhead"; agents should act on events. Ruoxi is entirely prompt-first today —
`CronService`/`HeartbeatService` exist but are wired only into the Telegram
daemon (`src/app/main.py:93-183`), never into the desktop sidecar.

**Multimodal bug triage became real in 2026.** The reason is mechanical:
multimodal models now read a screenshot and a stack trace *together*, without an
OCR pipeline between them, holding a full session (console + network) in context.
What used to be a 20-minute senior-QA reconstruction is a few seconds —
([OneClik](https://oneclik.app/blog/ai-bug-triage-2026)). Ruoxi already owns the
screenshot half of that input.

## 2. The asymmetry Ruoxi already owns

| Asset | Where it lives | Why it matters |
|---|---|---|
| Capture with app + window title | `shell/src-tauri/src/capture_store.rs:92-93`, `:112-113` | the target of an insertion is already recorded |
| Accessibility permission, plumbed | `shell/src-tauri/src/permissions.rs:12` (`accessibility`), `:30` (`Privacy_Accessibility`), `:59`, `ptt.rs:20` (`AXIsProcessTrusted`) | text insertion needs this exact grant; it is already requested for push-to-talk |
| A panel that never takes keyboard focus | `README.md` ("never takes keyboard focus") | the app to write into is still frontmost while the panel is open |
| Local capture store + memory | `capture_store.rs`, `memory.rs` | provenance for anything inserted: which capture, which answer |

Every competitor must win Screen Recording *and* Accessibility *and* build a
capture store. Ruoxi has all three and uses them only to read.

## 3. The gap, in one measurement

```
$ grep -rn "NSPasteboard\|pasteboard\|enigo\|type_text\|insert_text" \
    --include=*.rs --include=*.py shell/src-tauri/src src/app | wc -l
       0
$ grep -rn "frontmostApplication\|NSWorkspace" --include=*.rs shell/src-tauri/src | wc -l
       0
```

All `CGEvent` use in the shell is listen-only (`ptt.rs:95-108`,
`panel.rs:855`). The only write-capable surface in the product is the sidecar's
`exec`/`write_file`/`edit_file` sandboxed to `~/.nova`
(`src/app/infrastructure/tools/{shell,filesystem}.py`) — which cannot touch the
editor, the terminal, or the pull-request comment box the engineer is looking at.

So the sequence for an engineer today is: box the error → hold ⌥⇧V → read the
panel → **retype the fix into the editor**. The one step the product cannot do is
the step that costs the context switch it was built to remove. The RFCs knew:
"Machine control in v0" is a stated non-goal (`RFC-0001:50-54`) and OS-level
machine control is deferred to "v1, native adapter" (`RFC-0002:39-42`). This is
that v1, scoped to text.

## 4. Ranked shortlist

| # | Feature | Removes | Build | Risk |
|---|---|---|---|---|
| 1 | **Act in place** — insert/transform the answer into the app the capture came from | the retype + the switch back | M | medium: AX behaviour varies by app; needs a visible trust/undo story |
| 2 | **Capture → artifact** — one hotkey turns a capture into a PR-review comment, commit message, bug report, or ticket body | the blank-page cost of writing up what you just saw | S–M | low; it is prompting plus a destination list |
| 3 | **Watch, then act** — wire `CronService`/`HeartbeatService` into the sidecar so Ruoxi can watch a CI run, a PR, or a log tail and surface an answer unprompted | the polling loop | L | medium: background cost, notification fatigue, wake-ups |
| 4 | **Evidence bundle** — capture + console + network + env captured together for triage | the QA reconstruction | L | high: needs per-app integration; competes with in-app SDKs |

Ranking rule: value per week of build, on top of what exists. (1) reuses the
panel, the capture metadata and an already-granted permission. (2) is a morning
of prompting on top of (1)'s write path. (3) and (4) each stand alone and are
better positioned after (1) exists, because (1) is what makes an unprompted
answer usable.

## 5. Recommendation — promoted to a PRD

Written up as [`docs/prd/write-the-answer-in-place.md`](../../prd/write-the-answer-in-place.md)
in the same pull request as this note: nine requirements (R1 carries the captured
pid through to the ask, R2–R4 the accessibility / clipboard / selection paths,
R5–R9 the refusals, undo, degrade and provenance), each with a `cargo test --lib`
gate. One finding sharpened the pitch while writing it: the pid is *already* read
at capture time (`shell/src-tauri/src/capture.rs:227-228`) and used for exactly
one thing, excluding Ruoxi's own window (`:87`) — `to_new_capture` keeps `app`
and `title` and drops it (`:131-152`). So the address of the target app is not
missing infrastructure; it is a field that stops one function too early.

## 6. Rejected

- **Ambient watch first.** Right thesis, wrong order. An unprompted answer that
  still has to be retyped is a notification, not a productivity gain. Build (3)
  after (1) so a watched event can land directly in the target app.
- **Evidence bundle first.** Highest ceiling, highest cost, and it competes with
  products whose SDKs run inside the app being debugged. Ruoxi's advantage is
  being outside every app; do not spend it on per-app integrations yet.
- **Clipboard-only insert.** Cheapest, but it keeps the retype (paste into the
  right place is still a switch) and does not enable R3, which is the real win.
- **Character-by-character typing.** Works everywhere, breaks IME, autocomplete
  and undo stacks; the failure mode is a corrupted edit the user blames on us.

## 7. Open questions

1. Should ⌘⏎ insert, or insert-and-dismiss? (Insert-and-dismiss costs one less
   keystroke and one less chance to read what was written.)
2. Is R3 (transform selection) in the same PRD, or its own? It shares the write
   path but adds the read path.
3. Do we allow inserting into a terminal at all, given paste-safety prompts?

## Sources

- Atlassian *State of Developer Experience Report 2026* — https://www.miyagami.com/resources/news/ai-speeds-up-developers-but-friction-remains-atlassian
- Context-switch costs (Qatalog/Cornell 9.5 min, Mark 23 min, Jellyfish 15–30 min) — https://speakwiseapp.com/blog/context-switching-statistics
- Insert-in-place as the winning pattern (KeyShift) — https://keyshift.ai/blog/best-ai-assistants-for-windows-2026
- AI bug triage in 2026 — https://oneclik.app/blog/ai-bug-triage-2026
- Ambient agents (LangChain) — https://www.taskade.com/wiki/ai-agents/ambient-agents
- CGEvent paste failures / AX-first insertion — https://github.com/matthieu-labs/FluidVoice/blob/master/docs/cgevent-paste-research.md
- AI code review: CodeRabbit vs Bugbot — https://www.aicodereviews.io/blog/cursor-bugbot-vs-coderabbit
