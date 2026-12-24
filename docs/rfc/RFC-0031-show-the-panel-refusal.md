# RFC-0031 — Show the shell's refusal sentence in the panel error banner

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-0016](RFC-0016-bring-the-brain-back.md) (A brain that is down says so, and one control brings it back) — this RFC amends its panel error banner contract (§4.2), leaving the resting banner and link-refusal path unchanged
- **Relates to:** [RFC-0004](RFC-0004-voice-input-stt.md) (the local model refusal sentence) · [RFC-0011](RFC-0011-memory-surface-and-input.md) (the panel state machine) · [`docs/prd/verify-the-model-checksum.md`](../prd/verify-the-model-checksum.md) (R3, the refusal the person is owed)
- **Covers (PRD):** [`docs/prd/show-the-panel-refusal.md`](../prd/show-the-panel-refusal.md)
- **Measured on:** macOS 26.0.1 (25A362), Apple M4 — QA issue #259 evidence on `origin/stage` `1687bb80`, debug build
- **Milestone:** post-M3 — a refinement to the shipped model refusal and panel error path

---

## 1. Summary

The shell already sends the reason a local model refusal carries to the panel, and the
panel already listens for it; the message is then discarded and the banner paints fixed
copy instead. The event payload is typed with the message (`shell/ui/src/App.tsx:70`) and
received at `shell/ui/src/App.tsx:661-669`, but only the abort and link-refusal values are
read:

```text
$ nl -ba shell/ui/src/App.tsx | sed -n '661,670p'
   661        await listenTauri<ErrorPayload>("panel:error", (p) => {
   662          /* Older shell builds reported Esc's abort as `panel:error` with this
   663             message; a stopped ask must never paint the model-error banner. */
   664          if (p?.message === "aborted by user") returnToAsk();
   665          /* A voice/PTT ask refused by the down link arrives here as the exact
   666             `brain offline` message; prose that only contains it is a model
   667             error and keeps the model's banner. */
   668          else if (isLinkRefusal(p?.message)) leaveOnLinkRefusal();
   669          else setLiveState("error");
   670        }),
```

The error banner then ignores the event entirely and paints one hardcoded sentence
(`shell/ui/src/components/panel/PanelBanner.tsx:69-71`), rendered from
`shell/ui/src/components/panel/AnswerStream.tsx:144-145`. The shell side sends the real
reason from `shell/src-tauri/src/ask.rs:644-650` and `:791-794`; a corrupted speech model
reaches that path as the exact sentence `shell/src-tauri/src/voice.rs:683` emits:
`no voice model downloaded — Settings → Models`. QA issue #259 showed the app log carrying
that sentence while the panel painted **“Couldn’t reach the model. Your capture is safe
locally.”**

**The decision:** carry a non-empty `panel:error` message into panel state and render it
as the error banner's primary sentence, keeping the existing generic sentence only as the
fallback for a blank or absent payload. Clear the carried sentence whenever the panel
leaves the error state for a new ask or a terminal event, and keep the existing abort and
link-refusal branches ahead of it.

## 2. Motivation

- **A person with a damaged local model is sent to check the wrong thing.** The panel says
  the model could not be reached and offers Retry, while the shell's own sentence names
  the missing model and points at Settings → Models (QA issue #259).
- **Retry cannot fix a refusal that a model download or replacement would.** Repeating the
  ask with the same corrupt file produces the same log line and the same misleading banner;
  the cost is a loop of retries and a trip to Settings the banner never mentions.
- **The existing R3 promise is already checked at the shell but not at the window.**
  `docs/prd/verify-the-model-checksum.md:214-224` requires the person to see the refusal;
  the shell test proves the refusal is returned and emitted, while the panel drops it
  before paint.

## 3. Scope

### In

1. One optional error-message value on the panel's error state, fed only from a non-empty
   `panel:error` payload after the existing abort and link-refusal branches.
2. The error banner's primary sentence renders that value verbatim, with the existing
   generic copy as the fallback when the value is absent or blank.
3. Clearing the carried value on every transition out of the error state, so a later
   turn never inherits an earlier refusal.
4. One Playwright spec covering the verbatim sentence, the fallback, stale clearing, and
   the unchanged abort/link-refusal paths.
5. The shipped panel evidence image in the PRD's Visual section.

### Out

- Rewriting, translating or shortening the shell's error sentences. The shell owns the
  vocabulary and the panel quotes it.
- Deciding which errors are retryable or hiding the Retry button for non-retryable
  model refusals; that classification belongs to the shell and its own PRD.
- Changing the resting/restart banner, the link-refusal path or `panel:resting`.
- Adding a new event name, a new payload field, or a sidecar protocol change.
- Logging, telemetry, or a history of past errors.

## 4. Detailed Design

### 4.1 What the system does today

| Moment | Today | Evidence |
| --- | --- | --- |
| the shell refuses a recording with no usable model | emits `panel:error` with `{ message: "no voice model downloaded — Settings → Models" }` | `shell/src-tauri/src/voice.rs:683`, `shell/src-tauri/src/ask.rs:791-794` |
| the panel receives `panel:error` | reads `p.message` only for `aborted by user` and `isLinkRefusal`, then sets state `error` | `shell/ui/src/App.tsx:661-669` |
| the panel paints the error state | `AnswerStream` renders `PanelBanner kind="error"` with no message prop | `shell/ui/src/components/panel/AnswerStream.tsx:144-145` |
| the banner paints its sentence | fixed “Couldn’t reach the model. Your capture is safe locally.” copy | `shell/ui/src/components/panel/PanelBanner.tsx:69-71` |
| the banner paints its detail line | capture/time and offline copy remain below, with Retry on the right | `shell/ui/src/components/panel/PanelBanner.tsx:58-80` |

### 4.2 The decision

Preserve the non-empty message from `panel:error` in a `liveErrorMessage` state in
`App.tsx`, pass it through `ResultPanel` and `AnswerStream` to `PanelBanner`'s error arm,
and render it as the primary banner sentence; fall back to the current generic sentence
only when the value is empty after trimming. Reset it to `null` on every transition that
leaves the error state (`returnToAsk`, `leaveOnLinkRefusal`, a new capture/listening/
transcribing/token/complete/aborted/research-plan event, and Retry), so the sentence never
belongs to a later ask. The abort and link-refusal early branches stay exactly where they
are and never populate the value.

| Option | Cost | Why rejected |
| --- | --- | --- |
| Keep the generic headline and append the message to the small detail line | Smallest layout change | The headline remains the lie the person reads first, and a specific cause hidden below capture metadata still sends them to check keys and quota |
| Map known refusal strings to UI copy in the panel | UI owns a second vocabulary | Duplicates the shell's sentence and drifts the moment the shell changes; the shell already sends the words the person should read |
| Render every `panel:error` message including blank or unknown payloads | No fallback branch | Old builds or malformed payloads would paint an empty banner; the fallback keeps the banner useful without inventing a sentence |
| Hide Retry when the message names a missing model | Presumably helpful | Requires the UI to parse shell prose for policy; whether an error is retryable is the shell's decision and is out of scope here |
| Log the message in a toast instead of the banner | No state plumbing | The person is already looking at the panel that failed, and a log or transient toast is not where the answer sits |

### 4.3 Measurement protocol

On the development Mac (macOS 26.0.1, Apple M4, `pnpm`/Playwright against the production
build), run the new spec and the unchanged existing specs:

```bash
pnpm --dir shell/ui exec playwright test tests/panel-error-message.spec.ts
pnpm --dir shell/ui exec playwright test e2e/resting-ask.spec.ts
bash scripts/northstar/show-the-panel-refusal.sh
```

The northstar script prints the count of the four guarantees in the PRD's Northstar
section and exits 0 only at the target `4`.

### 4.4 Packaging

No new dependency, crate, binary, permission or bundle artifact. The change is one state
value through the existing React component tree and one Playwright spec; the shipping UI
build carries no new file beyond the spec and the evidence image.

### 4.5 Rollback

Revert the commit that changes `shell/ui/src/App.tsx`, `ResultPanel.tsx`, `AnswerStream.tsx`
and `PanelBanner.tsx`, and remove the new spec and northstar script. No settings key,
persisted file or shell command shape changes, so rollback is a code revert and a UI build.

## 5. Interfaces and data structures

- `App.tsx` state `liveErrorMessage: string | null`: set from `panel:error`'s `message`
  after trimming when non-empty and after the abort/link-refusal checks; reset to `null`
  on new ask and terminal panel events and on Retry.
- `ResultPanel` and `AnswerStream` accept an optional `errorMessage?: string | null` and
  pass it to the error arm of `PanelBanner`.
- `PanelBanner`'s error props gain `message?: string | null`; the visible primary sentence
  is `message?.trim() || "Couldn’t reach the model. Your capture is safe locally."`.
- No new event name, payload field, Tauri command, settings key or persisted structure.

## 6. Risks and failure modes

| Risk | How it shows up | Mitigation |
| --- | --- | --- |
| A refusal message outlives its turn | A later answer or new recording shows the old model refusal | Reset on every event that leaves the error state; R3's Playwright test exercises a new ask after an error |
| A blank or malformed payload paints an empty banner | An old shell or bad event leaves the banner with no sentence | R2's test emits missing and whitespace-only messages and requires the generic fallback |
| An abort or link refusal is painted as a model error | A dead link shows “Couldn’t reach the model” again | Existing early branches run before the error state; R3's test keeps abort and link refusals out of the error banner |
| A long refusal sentence overflows the banner row | The Retry control is pushed off or text is clipped | The banner's sentence flex item wraps; R1's test asserts the full sentence is visible alongside Retry |
| A raw shell error string reaches the banner verbatim | `ask.rs:793` forwards raw transcription errors (`whisper state: …`, `parakeet decode failed: …`) and `supervisor.rs:744`/`:857` forwards sidecar error text or `brain error`, so a technical string can appear as the headline | Accepted for this PRD, which renders the shell's message verbatim; the curated paths (`NO_VOICE_MODEL`, `GAVE_UP`, `brain timed out`, `brain restarted`) stay prose, and curating the remaining raw error strings belongs to the shell in a separate change |
| Existing resting/refusal specs depend on the banner's presence | Unrelated panel tests turn red | Keep the generic sentence as fallback and run `e2e/resting-ask.spec.ts` in the measurement protocol |

## 7. Open questions

None blocking. The exact wording of any shell refusal stays with the shell.

## 8. Dependencies

| Dependency | Kind | Version or pin | Why |
| --- | --- | --- | --- |
| `@playwright/test` | dev dependency | `1.62.1` (`shell/ui/package.json`) | The panel spec runs against the production build |
| `docs/prd/verify-the-model-checksum.md` | PRD | R3 | The refusal sentence this change surfaces |
| `docs/prd/bring-the-brain-back.md` | PRD | R4 | The error vs resting banner distinction this change preserves |

## 9. Acceptance mapping

| RFC section | Decision | PRD requirement | Gate |
| --- | --- | --- | --- |
| §4.2 | Render a non-empty `panel:error` message verbatim as the error banner headline | `R1` | `pnpm --dir shell/ui exec playwright test tests/panel-error-message.spec.ts --grep "shows the shell's refusal sentence"` → `1 passed` |
| §4.2 | Fall back to the generic copy for an absent or blank message | `R2` | `pnpm --dir shell/ui exec playwright test tests/panel-error-message.spec.ts --grep "falls back to the generic sentence"` → `1 passed` |
| §4.2, §5 | Clear the carried value on leaving error; keep abort and link refusals out | `R3` | `pnpm --dir shell/ui exec playwright test tests/panel-error-message.spec.ts --grep "clears a stale refusal and keeps abort and link refusals out"` → `1 passed` |
| §4.3 | The shipped panel shows the refusal in the evidence image | `R4` | `test -s docs/evidence/2026-12-24/show-the-panel-refusal/ui-panel-error.png` → exit 0 |

## 10. Milestone alignment

Post-M3 refinement to a shipped feature. It removes a misleading state on the existing
model-refusal path and unblocks no new scope; it should land before any new panel error
banner work.

## 11. Changelog

- 2026-12-24 — RFC written from QA issue #259 and the current panel error path.
