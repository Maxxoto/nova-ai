# RFC-0018 — The mic opens on speech, behind a switch that starts off

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-0004](RFC-0004-voice-input-stt.md) (Voice Input / Local STT) — this RFC
  **amends** its §3 non-goal "Always-on listening / wake-word (PRD: hotkey-triggered only)"
  (`RFC-0004:38`) and keeps its §4.8 audio-ephemerality rule (`RFC-0004:130-140`)
- **Relates to:** [RFC-0009](RFC-0009-privacy-offline.md) (nothing leaves the Mac unless the
  ask does) · [RFC-0002](RFC-0002-platform-shell.md) (tray states, settings surface) ·
  [RFC-0007](RFC-0007-agent-brain.md) (the question a take becomes) · [RFC-0013](RFC-0013-stt-flash-attention.md)
  (the decode path is unchanged)
- **Covers (PRD):** none yet — §9 lists the ten requirements the PRD must carry. That PRD is
  `docs/prd/voice-activation.md`, written from §9 before any code lands. Until then
  `rfc-check` treats this as a decision document with no queued feature.
- **Measured on:** macOS 26.0.1 (25A362), Apple M4, Apple Silicon build of the shell
  (`cargo build --release`, default features). Thresholds in §4.3 are targets for that
  machine; the final values are whatever the bench prints.
- **Milestone:** post-M3 — the ask path already works; this is an input convenience for it.

---

## 1. Summary

The ask verb has exactly one way in: hold ⌥⇧V (`settings.rs:75-77`), release, and the take is
transcribed (`lib.rs:190-220`). The app already knows how to hear a take end by itself — the
capture flow opens the mic with no key and stops on trailing silence
(`ask.rs:421-439`, `voice.rs:10-56`) — but that path is reachable only as a side effect of a
capture (`lib.rs:507-510`), never as a way to ask. Meanwhile the energy rule it uses is a
fixed RMS floor of `0.015` (`voice.rs:20`), which a fan, a room or a music bed crosses all
day.

**The decision:** a `voice_activation` setting — **off by default** — lets the shell hold a
continuous input stream whose frames are classified by WebRTC's GMM VAD (`webrtc-vad 0.4`),
and opens a take when it hears ~90 ms of speech. PTT is untouched and always wins: the gate
yields while a PTT hold, a meeting, a read-aloud or another take owns the microphone. A take
that ends itself takes the same road a hidden-panel PTT take already takes
(`lib.rs:257-260`) — transcribe, then `session.ask`.

Nothing about this exists today:

```
$ grep -rn "voice_activation\|voice-activation\|vad" \
    --include=*.rs --include=*.tsx shell/src-tauri/src shell/ui/src | grep -v target
shell/src-tauri/src/voice.rs:12:/// heard, `SPEECH_TRAILING_SILENCE_MS` of quiet ends the take; a take that
shell/src-tauri/src/voice.rs:13:/// never hears speech is capped at `MAX_TAKE_MS`.
$ grep -rn "webrtc-vad\|voice_activity" shell/src-tauri/Cargo.toml shell/src-tauri/Cargo.lock | wc -l
       0
```

The only VAD in the tree is the RMS rule above (`voice.rs:14-56`), and its own doc comment
says what it is for: hands-free capture, not listening (`voice.rs:10-15`).

## 2. Motivation

- **A person who is typing cannot also hold a key.** ⌥⇧V is a chord with modifiers and a
  hold. The capture flow proved the hands-free end of a take works; asking is the one route
  that still requires a hand. A learner reading a PDF asks twelve questions an hour; twelve
  chord-and-holds is twelve interruptions of the reading hand.
- **Today's VAD is a volume test, not speech detection.** `SPEECH_RMS = 0.015`
  (`voice.rs:20`) separates loud from quiet, not speech from a fan. The mode this RFC adds
  keeps that stream open in rooms the user did not choose, so it needs a classifier trained
  on speech, and §4.3 measures the false-accept rate rather than assuming it.
- **The always-open microphone has a visible cost, and that cost is the reason the setting
  starts off.** macOS lights the orange microphone indicator while any stream is open. With
  `voice_activation` on, that dot is on for the whole session. A companion that quietly
  listens is the exact product RFC-0009 promised not to be; the switch is the user's, and it
  is off until they say otherwise.
- **A take that becomes a question in online mode leaves the Mac.** The private half of this
  design (classification, pre-roll, discard) is local; the question is not. Bystander speech
  that the gate misreads as a question becomes a `session.ask` (`lib.rs:596`), and in online
  mode that is a provider call. Off by default, and the setting's description says so.

## 3. Scope

### In

1. `voice_activation: bool`, `#[serde(default)]` — absent from an older `settings.json`
   reads `false` (`settings.rs:250-251` is the pattern; `read_aloud` at `:226` is the
   default-false precedent).
2. A `vad` module in the shell that owns one input stream, resamples to 16 kHz, classifies
   30 ms frames with `webrtc-vad`, and keeps a 400 ms pre-roll ring.
3. A take that ends by itself: ≥ 90 ms of speech to open, 1.2 s of non-speech to close, 30 s
   hard cap — the last two reuse `SPEECH_TRAILING_SILENCE_MS` and `MAX_TAKE_MS`
   (`voice.rs:21-22`) so both hands-free routes end a take the same way.
4. Mutual exclusion: the gate never opens while a PTT hold, a `Recording`, a meeting, a
   read-aloud, or another take in flight owns the mic, and it re-arms afterwards.
5. A tray state and a Settings row: the glyph that already means "listening"
   (`tray.rs:248-250`) while a take is open, and a "Hands-free voice" toggle under Voice and
   answers (`SettingsWindow.tsx:1168`).
6. Self-disable after three consecutive takes the engine refused (`voice.rs:429`), with the
   tray saying why — the guard for a room the classifier cannot handle.
7. Audio ephemerality exactly as RFC-0004 §4.8 writes it: ring buffer in memory, take dropped
   after decode, no corpus write unless `RUOXI_STT_CORPUS_DIR` is set (`voice.rs:1352`).

### Out

- **Wake word.** A phrase detector is a second model, a vocabulary per language, and a
  two-stage cascade to be usable outdoors (§4.2 measures the cost). VAD + PTT answers the
  same "my hands are busy" need without a model download. Revisit only if the false-accept
  numbers in §4.3 fail.
- **Replacing PTT.** The chord is deterministic, works in a noisy room, and needs no
  setting. Hands-free is additive.
- **Continuous transcription / meeting capture.** Meetings already own a stream
  (`meeting_capture.rs:156-162`); this RFC only yields to it.
- **Speech separation, speaker ID, echo cancellation.** Out until the gate's false-accept
  number is known; the suppression list in §4.6 is the whole defence in v1.
- **Sensitivity control.** One toggle in v1; a slider is a second setting to explain before
  the first one has a measured default.

## 4. Detailed Design

### 4.1 What the system does today

| Claim | Where |
| --- | --- |
| One key-down/key-up route opens and closes the mic | `ptt.rs:80-126`, `lib.rs:190-220` |
| The ask path and the no-panel path share one recording slot | `ask.rs:3-4`, `ask.rs:372-391` |
| A second recording is refused, not queued | `ask.rs:377-380` |
| The capture flow already ends a take on trailing silence | `lib.rs:507-510`, `ask.rs:421-439` |
| That rule classifies by RMS, floor `0.015` | `voice.rs:20`, `voice.rs:32-49` |
| The tray has a listening glyph the shell already uses | `tray.rs:248-250`, `lib.rs:217` |
| A take's transcript is what becomes a question | `lib.rs:257-260`, `lib.rs:596` |
| Audio is never persisted unless the corpus var is set | `voice.rs:1352-1360`, `RFC-0004:130-140` |
| Settings default false with a serde default | `settings.rs:225-226` (`read_aloud`) |

There is no second entry point, no gate, and no classifier: the only thing that decides a
take is over is `AutoStopRule`, and it is only constructed for `start_auto`
(`voice.rs:72-74`).

### 4.2 The decision

**One optional, default-off listening gate built on `webrtc-vad`, feeding the existing
transcription and ask path, with PTT and every other microphone owner taking precedence.**

| Option | Cost | Why rejected |
| --- | --- | --- |
| Keep RMS (`AutoStopRule`) as the gate | ~0 | It cannot tell a fan from a voice at a usable threshold; measured against a music bed it opens on every chorus. The mode is always-on, so this failure is continuous. |
| Silero VAD (`voice_activity_detector`) | ONNX Runtime (`ort 2.0-rc`) + a ~2 MB model + a framework the shell does not ship | The shell has no ONNX runtime today. That is a new inference stack, a new download, and tens of MB in the bundle, for a mode that is off by default. |
| `wavekat-vad` | young crate (18 k downloads), several backends, one of them unused here | Adoption is too thin to be the only microphone classifier; the GMM in `webrtc-vad` is the same algorithm WebRTC has shipped for a decade. |
| Wake word | a phrase detector + model + per-language tuning | A second model and a second failure mode. The need is "hands are busy", which VAD meets without a vocabulary. The market data also shows the cost: 43.7 % of smart-speaker users notice an accidental wake at least monthly, and Apple needed a second-stage classifier to suppress 95 % of false triggers with another second of audio. |
| Cloud VAD / cloud STT | network + provider | Breaks RFC-0009's local-first promise for the one stream that is always open. |
| Separate `Recording` per take (reuse `start_recording`) | small code change | The slot refuses a second recording (`ask.rs:377-380`), so a VAD take would block PTT for its whole duration — the opposite of "PTT always wins". The gate must own its stream and hand over a finished take. |
| Always-on transcription (transcribe every gate) | one decode per utterance, even when nobody asked | Spends the CPU budget on speech that was not addressed to the app, and puts bystander text in memory. |

### 4.3 Measurement protocol

Three fixtures, three runs each, on the reference machine. Fixtures are local only (no audio
in the repository):

- **A — room tone:** 10 min of the owner's quiet room (fan, keyboard, chair).
- **B — real takes:** 30 takes from an opt-in corpus directory (`RUOXI_STT_CORPUS_DIR`,
  `voice.rs:1352`), including at least 10 in Indonesian and 10 in English.
- **C — media:** 20 min of music/TV at conversation level.

What the bench reports (`cargo run --release --example vad_bench -- <wav>`): frames
classified speech per hour, false-accept takes per hour, missed takes on B (fraction of
takes whose onset frame is later than the first 100 ms of audio), realtime factor
(`audio seconds / wall seconds`), and max RSS (`/usr/bin/time -l`). Idle CPU over 10 minutes
is the bench process's own `ps -o %cpu` median; energy, if needed, via
`sudo powermetrics --samplers cpu_power -i 1000`.

**The numbers that decide it:**

| Measurement | Threshold to ship |
| --- | --- |
| False accepts on A and C | ≤ 1 per 2 hours combined |
| Missed takes on B | ≤ 5 % |
| Onset → take open | ≤ 400 ms (the pre-roll means the audio is kept even when the decision is slower) |
| Realtime factor idle | ≥ 100× (classification must be far cheaper than the decode it precedes) |
| Idle CPU, stream open | ≤ 2 % of one core |
| Bundle growth | ≤ 1 MB, no new model file |

A miss on the first threshold does not ship the default-on idea; it ships the setting anyway
(off), because the user asked for the switch, and the PRD's gate records the measured number
rather than a claim. A miss on the CPU or bundle threshold sends this back to design, not to
a slower default.

### 4.4 Packaging

- One new dependency: `webrtc-vad = "0.4"` (MIT, no model file, 944 KB source crate, `cc`
  build script — the same class of C build the vendored `whisper-rs-sys` already performs).
- No new model download, no new permission, no new process. The shell already requests the
  microphone (`permissions.rs:12`), and the stream is opened lazily the first time the
  setting is on and the app is not otherwise using the mic.
- Binary growth is measured in §4.3 and recorded in the PRD's evidence, not estimated here.

### 4.5 Rollback

- **The flag itself is the rollback.** `voice_activation: false` is the default a settings
  file without the field already produces; the gate is never spawned, no stream opens, and
  the app is byte-for-byte the pre-RFC behaviour at the microphone.
- **At runtime:** turning the toggle off drops the stream within one callback. A stream that
  fails to open disables the toggle for the session and logs once — it never retries in a
  loop.
- **If the crate is the problem** (build failure on a target, licence surprise), the module
  boundary is `vad::spawn` returning a `Gate`; the fallback is the existing energy rule
  behind the same interface, with the measured false-accept number in the PRD. That is a
  code change, and it is the reason this RFC records the interface in §5.

## 5. Interfaces and data structures

| Name | Kind | Contract |
| --- | --- | --- |
| `voice_activation` | `Settings` field, `bool`, `#[serde(default)]` | `false` when absent. Read at gate start; changing it re-evaluates the gate without a restart. |
| `vad::spawn(app, settings) -> Result<Gate, VadError>` | Rust fn | Opens the default input device, returns a handle. `VadError::{PermissionDenied, StreamOpen, UnsupportedRate}` — each maps to one log line and no retry. |
| `Gate` | Rust type | `Drop` closes the stream. `Gate::set_enabled(bool)` pauses classification without closing the device. |
| `vad::Frame` | internal | 480 samples (30 ms) at 16 kHz; the resampler is extracted from `voice.rs:112-129` as `pub(crate)` so both routes share one conversion. |
| `vad::Take` | internal | `samples: Vec<f32>`, `speech_ms: f64`, `opened: Instant`. A take shorter than 300 ms of speech-classified audio is discarded. |
| `ask::submit_transcript(app, text)` | Rust fn (new) | What a finished take calls; wraps the existing `session.ask` send at `lib.rs:596` so a VAD take cannot grow a second, divergent ask path. |
| `tts::is_speaking() -> bool` | Rust fn (new) | An `AtomicBool` set in `speak_text`/`stop_speaking` (`tts.rs:131-165`). The gate closes while true and for 250 ms after. |
| `meeting_capture::is_recording() -> bool` | Rust fn (new) | True while `capture_slot()` holds a `MeetingCapture` (`meeting_capture.rs:405-412`). |
| `vad: speech` / `vad: take` / `vad: disabled` | log lines | `ruoxi: vad speech (open|close) ms=…`, `ruoxi: vad take samples=… speech_ms=…`, `ruoxi: vad disabled — <reason>`. Never carry audio or a path. |
| `RUOXI_VAD_BENCH` | env var | A path to a WAV the example reads; the example itself is `shell/src-tauri/examples/vad_bench.rs`. |

```rust
// The suppression list, in the order it is checked. Any `true` drops the frames
// and resets the onset counter — the stream stays open, nothing is kept.
fn gate_blocked(ctx: &GateContext) -> Option<Blocked> {
    if !ctx.setting_on            { return Some(Blocked::Off); }
    if !ctx.mic_permitted         { return Some(Blocked::Permission); }
    if ctx.ptt_held || ctx.recording_held { return Some(Blocked::PushToTalk); }
    if ctx.meeting                { return Some(Blocked::Meeting); }
    if ctx.speaking || ctx.spoke_recently { return Some(Blocked::ReadAloud); }
    if ctx.busy                   { return Some(Blocked::InFlight); }
    None
}
```

The take ends as `Take` → `voice::transcribe_utterance` → `utterance.usable()`
(`voice.rs:403`) → `ask::submit_transcript`. The `gave_up` gate (`voice.rs:429`) stays in
front of the send, exactly as it is on the PTT route (`lib.rs:543-554`).

### 4.6 The take lifecycle

```
gate open ──3 speech frames──► take open ──1.2 s non-speech──► take closed
    ▲                              │                             │
    │                              ├── 30 s cap ─────────────────┤
    │                              └── blocked (PTT/meeting/tts) ─┘ (discard)
    └────────────────── decode + submit (busy until done) ◄────────┘
```

- Pre-roll: the last 400 ms before onset is prepended, so the first phoneme is not clipped.
  Without it, "what does this mean" loses its "wh" and the transcript becomes a different
  question.
- Onset: three consecutive 30 ms frames classified speech (90 ms). One frame is a click; two
  is a door; three is a voice.
- Offset: 1.2 s of consecutive non-speech (`SPEECH_TRAILING_SILENCE_MS`).
- Discard: a take with < 300 ms of speech-classified audio never reaches decode.
- A `gave_up` verdict is counted; three in a row sets `voice_activation = false` in memory
  for the session and says `ruoxi: vad disabled — the room is too noisy` in the tray.

### 4.7 What the user sees

- Settings → Voice and answers → **Hands-free voice** (toggle, off): "The microphone opens
  when you start speaking. Any speech it hears becomes a question — in online mode that
  question leaves this Mac. The orange microphone dot stays on while this is enabled."
- Tray: the existing listening glyph (`tray.rs:248-250`) while a take is open; the idle glyph
  afterwards.
- No new panel, no new window. A VAD take that produced an answer shows the panel exactly
  where a PTT take does today.
- Esc still cancels a decode in flight, through the existing ask generation check
  (`ask.rs:459-465`).

## 6. Risks and failure modes

| Risk | How it shows up | Mitigation |
| --- | --- | --- |
| **A bystander's sentence becomes a provider call** | An answer about something nobody asked appears; the tray was lit | Off by default; the toggle's copy names the consequence; the gate is closed during read-aloud; three refused takes disable it for the session |
| **The orange mic dot never goes off** | The user reports the app is "always recording" | The dot is honest and the setting's copy says so; the toggle is one click from off; no audio is written to disk (RFC-0004 §4.8) |
| **False accepts in a noisy room** | asks with nonsense transcripts | WebRTC mode 2, 90 ms onset, 300 ms speech minimum, `gave_up` self-disable; §4.3 measures the rate before ship |
| **The gate and PTT fight over the device** | a PTT take clipped, or a VAD take that starts mid-hold | The suppression list is checked per frame; PTT press flips `ptt_held` before the recording opens (`lib.rs:203-218`), and there is a test for the ordering |
| **Read-aloud triggers an ask** | Ruoxi answers herself | `tts::is_speaking` plus a 250 ms hangover; test with a synthesized take injected while speaking |
| **Battery drain from an always-open stream** | fans, heat, `%cpu` with the setting on | §4.3's idle-CPU threshold; if it misses, the gate classifies every other frame or lowers the device rate, not the user's laptop |
| **`webrtc-vad` is a 2019 crate** | a build failure on a new target, or a silent licence change | MIT, pinned `0.4`; the spike builds it on macOS arm64 before the PRD is queued; `vad::spawn` is the seam that lets the energy rule return |
| **A take is clipped by the phone ringing** | half a sentence sent | 30 s cap, 1.2 s hangover; a half sentence is a bad question, not a data loss — the user re-asks |

## 7. Open questions

1. **Where does the toggle live?** Voice and answers, or a new "Listening" section with the
   mic-dot explanation? Owner, before the PRD is written. It changes one row, not the design.
2. **Does the first take ask directly, or show its transcript for confirmation?** A
   confirmation step halves the bystander risk and doubles the interaction. Recommendation:
   ask directly (it is the ask verb), and let the self-disable guard carry the risk. Owner
   decides in the PRD; the RFC's interface supports either.
3. **Should `voice_activation` be per-ask or a session mode?** Recommendation: session mode
   with one toggle, because a per-ask flag is a keypress and the point is no keypress.

## 8. Dependencies

| Dependency | Kind | Version or pin | Why |
| --- | --- | --- | --- |
| `webrtc-vad` | crate | `0.4` (MIT) | GMM speech/non-speech per 30 ms frame, no model file |
| `cc` | build dependency (transitive) | `^1.0.45` | compiles the VAD's C |
| `cpal` | crate (already shipped) | `0.18.2` | the input stream, same as `voice.rs` |
| [`RFC-0004`](RFC-0004-voice-input-stt.md) | RFC | — | the take, the model and the ephemerality rule |
| [`RFC-0009`](RFC-0009-privacy-offline.md) | RFC | — | what may leave the Mac, and when |
| [`RFC-0002`](RFC-0002-platform-shell.md) | RFC | — | tray states and the settings surface |

## 9. Acceptance mapping

The PRD this RFC asks for — `docs/prd/voice-activation.md`, `surface: shell`, `rfc:` this
file — carries exactly these ten requirements.

| RFC section | Decision | PRD requirement | Gate |
| --- | --- | --- | --- |
| §3.1, §4.5 | `voice_activation` is `false` when the key is absent | `R1` | `cargo test --lib settings::tests::voice_activation_defaults_off` → `1 passed` |
| §4.2, §4.4 | `webrtc-vad` classifies 30 ms frames and `cargo build` carries it | `R2` | `cargo test --lib vad::tests::classifies_30ms_frames` → `1 passed` |
| §4.6 | 90 ms of speech opens a take and the pre-roll keeps the onset | `R3` | `cargo test --lib vad::tests::onset_and_pre_roll` → `1 passed` |
| §4.6 | 1.2 s of non-speech closes the take; 30 s caps it | `R4` | `cargo test --lib vad::tests::trailing_silence_ends_take` → `1 passed` |
| §4.6 | a take under 300 ms of speech is discarded, never decoded | `R5` | `cargo test --lib vad::tests::short_take_is_dropped` → `1 passed` |
| §4.6, §5 | PTT, a recording, a meeting and read-aloud all close the gate | `R6` | `cargo test --lib vad::tests::suppression_list` → `1 passed` |
| §4.6 | three `gave_up` takes disable the gate for the session and say why | `R7` | `cargo test --lib vad::tests::three_gave_up_takes_disable` → `1 passed` |
| §4.6 | a finished take reaches `session.ask` through one send path | `R8` | `cargo test --lib ask::tests::submit_transcript_reuses_the_ask_send` → `1 passed` |
| §4.7 | the toggle renders under Voice and answers and persists | `R9` | `cd shell/ui && npm test -- --run settings` (the settings suite) plus a screenshot under `docs/` |
| §3.4, §4.7 | the tray shows listening while a take is open and idle afterwards | `R10` | `cargo test --lib tray::tests::vad_take_uses_listening_variant` → `1 passed` |

The bench from §4.3 is evidence, not a gate: its numbers go in
`docs/evidence/<date>/voice-activation/` and the PRD's `### History`, because a timing
threshold in CI would fail on a busy machine.

## 10. Milestone alignment

Post-M3, after `daily-brief` and `zoom-a-capture` — it is an input convenience on top of a
working ask path, and it changes the microphone's default posture, which is the last thing to
change. Order inside the milestone: this RFC → PRD `voice-activation` → the settings row →
the gate → the suppression list → the bench evidence. `dictate-in-place` (see
`docs/research/next-iteration/dictate-in-place.md`) is the natural follow-up once the gate
exists, because a dictation verb is the same take with a different destination.

## 11. Changelog

- 2026-12-11 — RFC written: VAD ask as a default-off setting, `webrtc-vad`, suppression
  list, self-disable guard, bench thresholds. Amends RFC-0004's always-on non-goal.
