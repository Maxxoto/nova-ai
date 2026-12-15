# Next iteration: let the voice write, not only ask

- **Owner:** Maxxoto
- **Date:** 2026-12-11
- **Question:** the ask verb is hands-free-capable and the answer already inserts in place —
  which unbuilt capability removes the most daily friction per week of build, on top of what
  shipped?
- **Verdict:** **dictate in place** — the same ⌥⇧V take, transcribed locally and written into
  the focused text field instead of sent to the brain. The microphone, the model and the
  accessibility write path already exist and are measured; the missing piece is a verb and a
  target. Recommended to be specced as `docs/prd/dictate-in-place.md` after
  [RFC-0018](../../rfc/RFC-0018-voice-activity-detection.md) lands, because the gate that RFC
  adds is what makes hands-free dictation worth having.

## Method

- Repo recon over `shell/src-tauri/src/` (voice, insert, ask, settings, ptt), `docs/prd/`
  (34 PRDs, statuses read), `docs/rfc/` (18 RFCs at the time of writing), and
  `docs/evidence/2026-12-10/` for measured speech numbers.
- Web research through the Tavily MCP, 2026-12-11: dictation market and complaints, desktop
  assistant feature sets, developer and knowledge-worker friction surveys, ambient-agent
  trust research, local-first privacy demand. Sources at the end; the market figures are
  secondary reporting, labelled as such where used.

## 1. What the market actually reports

**Dictation is a real, large, subscription market in 2026 — and it is cloud-first.** Wispr
Flow reportedly raised $280M in August 2026 at a $2B valuation, after $81M across earlier
rounds, with ~100M words spoken per week and ~70 % twelve-month retention (`wearetenet`,
`valueaddvc`, `postbeam` — aggregator figures, not audited). It charges ~$12/month. The
privacy-first local alternative, Superwhisper, is the exception, and its selling line is
exactly the one Ruoxi can make for free: the audio never leaves the Mac
(`dictationdatabase`, `mrktcorrect`). Long-run usage is documented, not hypothetical: one
journalist dictated 352,000 words over 105 days on Aqua Voice, ~3,350 words/day
(`digitalapplied`).

**The complaints are the gap.** Wispr Flow's reviews repeat three things: sustained CPU and
memory use, accuracy drifting through 2026, and cloud processing
(`dictationdatabase`). Superwhisper's reviews repeat the opposite trade-off: local, private,
and a configuration burden — model management is the user's job (`dictationdatabase`).
Nobody ships *local, private, zero-setup, and free of a second subscription*.

**The assistant market has the mirror-image gap.** Screen-aware assistants sell the screenshot
and the answer (Jarvis, Wezzly, Meta's Mac app); dictation tools sell the text field. The
business PRD already wrote this down: screen-aware tools skew to meetings, dictation tools
write text but do not understand
([`docs/ruoxi_prd.md:29`](../../ruoxi_prd.md)). Ruoxi is the only product in the repo's world
with a local STT, a screenshot, a memory, **and** an accessibility write path.

**Friction did not go away when AI arrived.** Atlassian's *State of Developer Experience
Report 2026* (n > 1,500): 87 % say AI helps them work faster, but only **28 %** report less
friction, and 65 % spend time correcting AI work that missed the intent
(`miyagami`). Knowledge workers are interrupted every two minutes — ~275 times a day — and
the average focus block is short of half an hour (`coommit`, `speakwiseapp`, citing
Microsoft's Work Trend Index). Anything that keeps the hands and the eyes in the same window
attacks that number; anything that opens a second window adds to it.

**Proactivity has a trust budget.** The 2026 ambient-agent literature converges on the same
number: users tolerate on the order of **three to five unsolicited AI notifications a day**
across every app combined, and each low-value ping withdraws from a limited trust budget
(`zylos`, `contextlimit`). A CHI 2025 study found proactive coding assistance raises
efficiency and disrupts flow, and presence indicators only partially close the gap
(`zylos`). That does not reject ambient work — it rejects ambient work as the *next* thing to
build.

## 2. What Ruoxi already owns

| Asset | Where it lives | Why it matters for dictation |
| --- | --- | --- |
| A measured local STT | `voice.rs:199-232`, evidence [`gpu-speech-backend/R5`](../../evidence/2026-12-10/gpu-speech-backend/R5.md) | 3.219 s utterance → **219 ms** Metal, **395 ms** BLAS on the reference M4. Faster than a cloud round trip. |
| The whole take lifecycle | `voice.rs:55-195`, `ptt.rs:80-126` | key-down opens the stream, key-up stops it, one thing to route differently. |
| An accessibility + clipboard write path | `insert.rs:640-658` (`insert_answer`), `:698-790` (focus guard), `:834` (`undo_insertion`) | Insert, paste fallback, secure-field refusal and undo are already built and tested. |
| A frontmost-app + focus reader | `insert.rs:354-380`, `:948-990` | The pieces for "where is the caret right now" exist inside the focus guard. |
| A single place a take becomes a question | `lib.rs:596` (`brain.send("session.ask", params)`) | The one line a dictation verb does not cross. |
| A model on disk, no per-use cost | `voice.rs:634-649` (`resolve_model_path`) | A dictation feature costs no inference bill, so it can be unlimited where the competition meters. |

## 3. The gap, in one measurement

```
$ grep -rn "dictat" shell/src-tauri/src shell/ui/src src/app \
    --include=*.rs --include=*.tsx --include=*.py | wc -l
       0
$ grep -n "session.ask" shell/src-tauri/src/lib.rs
107:            brain::session_ask,
596:            let _ = brain.send("session.ask", params);
$ grep -rn "insert_answer" shell/src-tauri/src | wc -l
       2
```

Every take becomes a question: there is exactly one send, and it is `session.ask`. The write
path exists but is addressed only by a *capture*:

```rust
// insert.rs:41-52 — the shipped rule
pub fn from_capture(capture: &CurrentCapture) -> Result<Self, InsertRefusal> {
    match capture.target_pid {
        Some(pid) => Ok(Self { capture_id: capture.id.clone(), pid }),
        None => Err(InsertRefusal::NoCapturedTarget { capture_id: capture.id.clone() }),
    }
}
```

That refusal is deliberate — "never guess at the frontmost application" (`insert.rs:38-43`).
Dictation is the one case where the frontmost application at key-down is not a guess: the
person is typing in it. Extending the addressing rule is the feature's central design
decision, and it is exactly the kind of change that needs an RFC section and a test, not a
shortcut.

So the sequence for a long Slack message, PR review or email today is: open a dictation app
(paid, likely cloud) or type it. Ruoxi hears the same words, transcribes them locally in
~200 ms, and throws the transcript away after asking one question about it.

## 4. Ranked shortlist

Ranking rule: value per week of build, on top of what shipped, against the friction numbers
above.

| # | Feature | Removes | Build | Risk |
|---|---|---|---|---|
| 1 | **Dictate in place** — a second voice verb: the take is transcribed and written into the focused field, no brain call | the keyboard for long text; the $12/month cloud dictation app; the switch to it | M | medium: the addressing rule changes; AX behaviour varies; needs a clear target/undo story |
| 2 | **Capture → artifact** — one hotkey turns a capture into a PR-review comment, commit message, bug report or ticket body | the blank-page cost of writing up what you just saw | S–M | low; prompting plus a destination list on top of the shipped insert path |
| 3 | **Watch, then act** — wire `CronService`/`HeartbeatService` into the desktop sidecar so Ruoxi can watch CI, a PR or a log tail and say something unprompted | the polling loop | L | medium: the 3–5/day trust budget, background cost, and no notification channel beyond the tray |
| 4 | **Local file transcription** — drop an audio/video file, get a note in the vault | the upload-and-wait transcription service | M | low value: MacWhisper and Apple Dictation already own this, and the existing meeting path covers long audio |

Why (1) beats (2): (2) is a prompt and a destination picker on top of an insert path that
already works — valuable, but it makes one existing answer land better. (1) removes a
different input device from the loop for every long message of the day, and the measured
latency already beats the category leader's cloud round trip. It also gives RFC-0018's gate a
destination that is worth turning on: "hands-free voice" is a novelty when every take becomes
a question; it is a working mode when a take can become text.

Why (1) beats (3): (3) has the higher ceiling and the lower confidence. Three to five
unsolicited pings a day is the entire budget, and Ruoxi has no notification surface trained
yet. Build it after a verb exists that can land a watched event somewhere useful.

## 5. Recommendation — what the PRD would carry

Not written yet. Written only after RFC-0018, because the two share the microphone rules.
`docs/prd/dictate-in-place.md`, `surface: shell`, `rfc:` RFC-0004 (the take) with a section in
RFC-0018 for the gate. The eight requirements it needs:

1. **A second voice verb, not a hidden mode.** A second chord (⌥⇧D) opens a dictation take;
   ⌥⇧V stays ask. Visible in Settings → Voice and answers next to the PTT hotkey, and it
   works with the panel closed — the text field has focus, not the panel.
2. **The target is the frontmost application captured at key-down**, addressed by pid, never
   re-read at insert time. A focused text element that does not take a write is a refusal
   with a sentence, not a silent no-op.
3. **Verbatim transcript, no brain hop.** The local engine's text is inserted as spoken
   (punctuation from the model's own decoding). Clean-up — filler removal, list formatting —
   is a later, opt-in pass, because that is the part users distrust and the part that costs a
   provider call.
4. **Offline by construction.** Dictation never touches the network, so it works with the
   offline default on. This is the privacy claim the cloud competitors cannot make.
5. **The shipped write path is reused, not copied**: `insert_text_with`, the focus guard, the
   secure-keyboard refusal and `undo_insertion` (`insert.rs:698-790`, `:834`). One new
   refusal variant for "no dictation target".
6. **Provenance gets a no-capture path.** `record_insertion` needs a `capture_id`
   (`insert.rs:663-676`); a dictation insertion has none. Decide: a nullable column with
   `"dictation"` as the method, or no record at all. The store's answer belongs in the PRD.
7. **Esc before release cancels the take; ⌘Z after it undoes the insertion.** Both behaviours
   already exist for the answer path and must not diverge.
8. **Budget: key-up → text in the field ≤ 700 ms p50, ≤ 1.5 s p95** on the reference machine.
   The measured decode is 219 ms (Metal) / 395 ms (BLAS) for a 3.2 s utterance; the rest is
   the write and the app's own event loop.

What it deliberately does not do: it does not clean up the words, does not format them, does
not translate, and does not send anything anywhere. Those are the features the $2B company
sells; the local, free, verbatim version is the one no one ships.

## 6. Rejected

- **A cloud formatting layer.** Filler removal and rewriting are what make a dictation app
  feel polished, but a cloud call per utterance breaks the local-first promise and the
  offline default (`RFC-0009`). If clean-up ships, it ships as a local prompt the user can
  refuse.
- **Hands-free dictation in v1.** A misheard *question* is ignorable; a misheard *insertion*
  lands in the document, at the caret, in the middle of a sentence. Dictation stays a held
  key until the gate's false-accept number is measured, and then it is opt-in per verb.
- **A "dictation keyboard" product.** The business PRD says Ruoxi is not one
  ([`docs/ruoxi_prd.md:57`](../../ruoxi_prd.md)); the distinction survives: this is a second
  destination for the same take, not a keyboard replacement, and it stays inside the
  tray-companion surface.
- **Ambient watch first.** Right thesis, wrong order — see §4.
- **File transcription first.** The category is owned by one-time-purchase local apps, and
  the meeting path already covers the long-audio case.

## 7. Open questions

1. **Second chord or a mode toggle?** Chord is discoverable and one gesture; a toggle keeps
   the keymap small but hides which verb is armed. Owner, before the PRD.
2. **Does the panel show the transcript before it inserts?** A preview costs a look and saves
   a wrong insertion. Recommendation: insert directly, keep ⌘Z, and show the tray listening
   state; owner decides.
3. **Does a dictation count as a capture?** It has text and a destination but no screenshot.
   If yes, the store's `CaptureRecord` grows a variant; if no, provenance for dictations is a
   separate table. Data-model decision, PRD.
4. **Is a dictation insertion subject to the same trim/retention policy?** It should be — one
   store, one policy — but the PRD has to say it.

## Sources

- Atlassian *State of Developer Experience Report 2026* — https://www.miyagami.com/resources/news/ai-speeds-up-developers-but-friction-remains-atlassian
- Interruption and context-switch numbers, 2026 — https://coommit.com/blog/notification-overload-statistics-2026 · https://speakwiseapp.com/blog/knowledge-worker-productivity-statistics
- Ambient-agent trust budget and notification tolerance — https://zylos.ai/research/2026-07-16-desktop-agent-uis-ambient-computing · https://www.contextlimit.llc/blog/what-is-a-proactive-ai-agent-2026
- Wake-word false triggers and two-stage detection — https://voxbooster.com/blog/far-field-smart-speaker-beamforming-wake-accuracy-statistics-2026
- Wispr Flow size, revenue and funding (aggregator) — https://www.wearetenet.com/blog/wispr-flow-statistics · https://valueaddvc.com/blog/wispr-flow-2b-valuation-280m-series-b-ai-dictation-2026 · https://www.postbeam.ai/blog/how-wisprflow-grows
- Dictation review complaints and local-vs-cloud split — https://www.dictationdatabase.com/blog/wispr-flow-vs-superwhisper · https://mrktcorrect.com/blog/wispr-flow-vs-superwhisper · https://www.getvoibe.com/resources/wispr-flow-vs-superwhisper
- Long-run dictated usage — https://www.digitalapplied.com/blog/ai-dictation-tools-2026-wispr-superwhisper-compared
- Desktop assistants and the in-place pattern — https://www.ahsk.app/blog/best-ai-apps-in-2026-desktop-tools-that-act-instead-of-chat · https://wezzlycompanion.com/blog/best-ai-desktop-assistants-2026
- On-device VAD trade-offs (classical vs neural) — https://smallest.ai/blog/voice-activity-detection-for-real-time-voice-apps-latency-false-triggers-and-production-tuning
