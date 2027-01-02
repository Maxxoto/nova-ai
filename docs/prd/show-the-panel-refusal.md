---
feature: show-the-panel-refusal
branch: feat/show-the-panel-refusal
base: stage
rfc: docs/rfc/RFC-0031-show-the-panel-refusal.md
surface: ui
visual: true
order: 210
depends: []
---

# Show the shell's refusal sentence in the panel

- **Owner:** Maxxoto
- **Status:** Proposed — awaiting review
- **Refs:** QA issue #259 (`verify-the-model-checksum`: corrupt speech model shows generic
  model error instead of the refusal sentence) · `docs/prd/verify-the-model-checksum.md:214-224`
  (R3: the person sees the refusal) · `shell/ui/src/App.tsx:70`, `:661-669`
  (`ErrorPayload` and the listener that drops the message) ·
  `shell/ui/src/components/panel/PanelBanner.tsx:45`, `:69-71` (hardcoded error copy) ·
  `shell/ui/src/components/panel/AnswerStream.tsx:144-145` (error arm renders the banner) ·
  `shell/src-tauri/src/ask.rs:644-650`, `:791-794` (the shell emits the refusal message) ·
  `shell/src-tauri/src/voice.rs:683` (the corrupted-model sentence) · RFC-0031

## 1. Problem

A damaged or missing local model is refused by the shell with a sentence that names the
cause and where to fix it, and the panel replaces that sentence with “Couldn’t reach the
model. Your capture is safe locally.” The PRD that added the verification already promised
the person would see the refusal (`docs/prd/verify-the-model-checksum.md:214-224`), and the
shell emits it:

```text
$ nl -ba shell/src-tauri/src/ask.rs | sed -n '791,794p'
   791	        Err(e) => {
   792	            eprintln!("ruoxi: ask transcription: {e}");
   793	            emit(app, "panel:error", json!({ "message": e }));
   794	        }
```

QA issue #259 reproduced a corrupt `ggml-parakeet-tdt-0.6b-v2-q5_0.bin` on
`origin/stage` `1687bb80`: the log read

```text
ruoxi: ggml-parakeet-tdt-0.6b-v2-q5_0.bin is not the bytes its row publishes: expected sha256 f2d2b6eabaf77c8c67109e365db72fc4e20d69b52d1af184f3211ec7c530ae04, on disk 5f70bf18a086007016e948b04aed3b82103a36bea41755b6cddfaf10ace3c6ef — the engine stays closed
ruoxi: ask transcription: no voice model downloaded — Settings → Models
```

while the panel showed only **“Couldn’t reach the model. Your capture is safe locally.”**
with a Retry button. The reason is that the listener keeps no message:

```text
$ nl -ba shell/ui/src/App.tsx | sed -n '661,670p'
   661	        await listenTauri<ErrorPayload>("panel:error", (p) => {
   662	          /* Older shell builds reported Esc's abort as `panel:error` with this
   663	             message; a stopped ask must never paint the model-error banner. */
   664	          if (p?.message === "aborted by user") returnToAsk();
   665	          /* A voice/PTT ask refused by the down link arrives here as the exact
   666	             `brain offline` message; prose that only contains it is a model
   667	             error and keeps the model's banner. */
   668	          else if (isLinkRefusal(p?.message)) leaveOnLinkRefusal();
   669	          else setLiveState("error");
   670	        }),
$ nl -ba shell/ui/src/components/panel/PanelBanner.tsx | sed -n '69,71p'
    69	          <span className="flex-1 font-ui text-[13px] leading-[1.4] text-destructive">
    70	            Couldn’t reach the model. Your capture is safe locally.
    71	          </span>
```

Cost: a person with a damaged speech model is told the model is unreachable and offered a
Retry that cannot repair the file, while the actual sentence naming the missing model and
Settings → Models never reaches the screen. The same discard hides every other shell
refusal that travels on `panel:error` (timed out, restarted, transcription refused).

## 2. Solution

Carry a non-empty `panel:error` message through the panel's state into the error banner
and render the shell's sentence as the banner's primary line, keeping the current generic
sentence only as the fallback for an absent or blank payload and keeping the capture/offline
detail line and Retry control unchanged. Clear the carried sentence on every transition
out of the error state so a later ask never inherits an earlier refusal, and leave the
abort and link-refusal early branches exactly as they are (RFC-0031).

| Rejected | Reason |
| --- | --- |
| Keep the generic headline and append the message as a second detail line | The headline still tells the person the wrong cause first; the refusal must replace it, not hide under capture metadata |
| Map known refusal strings to new UI copy in the panel | Duplicates the shell's vocabulary and drifts when the shell changes; the shell's own sentence is the contract |
| Render every payload including blank or unknown values | An old or malformed payload would paint an empty banner; the generic fallback keeps the banner readable |
| Hide Retry when the message names a missing model | Requires the UI to parse shell prose for retry policy; whether an error is retryable belongs to the shell and is out of scope |
| Show the refusal as a toast or log line instead of the banner | The person is already looking at the panel that failed; the sentence belongs where the failure is shown |

## Northstar

- **Metric:** Count of the four guarantees that hold: a non-empty `panel:error` message is painted verbatim in the error banner, an absent or blank payload falls back to the generic sentence, a new ask or terminal event clears a stale message while abort and link refusals stay out of the error banner, and the shipped panel evidence image exists
- **Command:** `bash scripts/northstar/show-the-panel-refusal.sh` → one number on stdout, exit 0 only when the count equals the target
- **Target:** 4
- **Last measured:** 4 — 2026-12-31

## 3. Requirements

- [x] R1 — When the shell emits `panel:error` with a non-empty `message`, the panel shall
  render that exact trimmed sentence as the primary line of the error banner, keep the
  Retry control and the capture/offline detail line, and never replace the message with
  the generic “Couldn’t reach the model” copy.
  - Serves: the shell's refusal sentence is emitted and discarded, so a damaged model is reported as an unreachable model.
  - Gate: `pnpm --dir shell/ui exec playwright test tests/panel-error-message.spec.ts --grep "shows the shell's refusal sentence"` → `1 passed`
  · evidence: docs/evidence/2026-12-24/show-the-panel-refusal/R1.md
- [x] R2 — When `panel:error` arrives with a missing, empty or whitespace-only message, the
  panel shall show the existing generic “Couldn’t reach the model. Your capture is safe
  locally.” sentence so the error banner is never blank.
  - Serves: an older or malformed event must not paint an empty error banner.
  - Gate: `pnpm --dir shell/ui exec playwright test tests/panel-error-message.spec.ts --grep "falls back to the generic sentence"` → `1 passed`
  · evidence: docs/evidence/2026-12-24/show-the-panel-refusal/R2.md
- [x] R3 — When a later ask starts or the panel enters another non-error state after an
  error, the panel shall discard the previous refusal sentence, and an `aborted by user`
  or link-refusal `panel:error` shall still take its existing path without painting the
  error banner or storing its message.
  - Serves: a stale refusal must not attach to a later answer, and the link-resting contract must stay intact.
  - Gate: `pnpm --dir shell/ui exec playwright test tests/panel-error-message.spec.ts --grep "clears a stale refusal and keeps abort and link refusals out"` → `1 passed`
  · evidence: docs/evidence/2026-12-24/show-the-panel-refusal/R3.md
- [x] R4 — The PRD shall show the shipping panel error banner with the shell's corrupt
  model refusal sentence, the capture-safe detail line and Retry.
  - Serves: a review of a visible change nobody can see
  - Gate: `test -s docs/evidence/2026-12-24/show-the-panel-refusal/ui-panel-error.png` → exit 0
  · evidence: docs/evidence/2026-12-24/show-the-panel-refusal/R4.md

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. Because this is a
`surface: ui` PRD, every requirement also runs `pnpm --dir shell/ui build` alongside that
gate.

## 4. Visual

![The panel error banner showing the shell's refusal sentence "no voice model downloaded — Settings → Models" with the capture-safe detail line and Retry](docs/evidence/2026-12-24/show-the-panel-refusal/ui-panel-error.png)

The image is the shipping panel after R1–R3 land, with a `panel:error` event carrying the
corrupt-model refusal sentence. It shows that sentence as the banner headline, the capture
detail line below and the Retry control beside it.

## 5. Out of scope

- Rewriting, translating or shortening any shell refusal sentence.
- Deciding retryability or hiding Retry for non-retryable model refusals.
- Changing the resting/link-refusal banner, its phases or `panel:resting`.
- Adding a new event name, payload field, sidecar change or persisted state.
- Logging, telemetry or an error history.

## 6. History

- 2026-12-24 — PRD written from QA issue #259, the emitted `panel:error` refusal at
  `ask.rs:791-794` / `voice.rs:683`, and the dropped message at `App.tsx:661-669`.
- 2026-12-24 — review fixes: unified the `refused_ask_event` citation at
  `ask.rs:644-650` and recorded the raw transcription error path (`ask.rs:793`) as an
  RFC §6 risk. The Visual embed keeps the `docs/evidence/…` path because `features.py
  prd-check` requires that exact repo-root form; a checker fix belongs in a separate PR.
- 2026-12-24 — R1 landed: the trimmed `panel:error` message is carried into the error
  banner as its primary sentence; gate `1 passed`; evidence at
  `docs/evidence/2026-12-24/show-the-panel-refusal/R1.md`.
- 2026-12-24 — R4 landed: added the `panel-error` capture group and committed the
  shipping error-banner image with the shell's corrupt-model refusal sentence; gate
  `test -s` exit 0; evidence at `docs/evidence/2026-12-24/show-the-panel-refusal/R4.md`.
- 2026-12-24 — R3 landed: `setLiveState` clears the carried refusal on every non-error
  transition (new ask, terminal event, abort, link refusal, Retry); gate `1 passed`;
  evidence at `docs/evidence/2026-12-24/show-the-panel-refusal/R3.md`.
- 2026-12-24 — R2 gated: missing, empty and whitespace-only `panel:error` payloads fall back to the generic sentence; added the R2 Playwright spec and evidence.
- 2026-12-24 — northstar: the PRD named `scripts/northstar/show-the-panel-refusal.sh` but the script was never checked in. Added it to run the three `panel-error-message.spec.ts` gates plus the PRD-linked panel image check; it measured `4` against the target of `4`, and the audit of the error-banner path found Retry wired to `session_ask` / `brain_restart` with no dead control. Evidence: `docs/evidence/2026-12-24/show-the-panel-refusal/northstar.md`.
- 2026-12-31 — northstar measured `4` against target `4`; audit found the error banner's Retry button was enabled when no shell handler existed. Added a test-first disabled guard in `PanelBanner.tsx` (`disables Retry when the panel has no shell handler`, red then green, full spec `4 passed`). Evidence: `docs/evidence/2026-12-31/show-the-panel-refusal/northstar.md`.
