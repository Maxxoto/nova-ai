# RFC-0034 — Live conversation over LiveKit with local STT and Resemble WebSocket TTS

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-0004](RFC-0004-voice-input-stt.md) (Voice input / local STT) · [RFC-0007](RFC-0007-agent-brain.md) (agent brain)
- **Relates to:** [RFC-0005](RFC-0005-voice-output-tts.md) (voice output) · [RFC-0009](RFC-0009-privacy-offline.md) (offline rule) · [RFC-0018](RFC-0018-voice-activity-detection.md) (VAD) · [RFC-0022](RFC-0022-live-context-privacy.md) (live context privacy)
- **Covers (PRD):** [`docs/prd/live-conversation.md`](../prd/live-conversation.md)
- **Measured on:** macOS 26.0.1 (25A362), Apple M4 — `origin/stage` `918cac56`, Phase 0 spike scaffold
- **Milestone:** post-M3 — live voice on top of the shipped PTT, capture and meeting flows

---

## 1. Summary

Ruoxi has one-shot voice: a PTT take records samples into a `Vec<f32>`, releases,
and transcribes after the release (`shell/src-tauri/src/voice.rs:55`, `:208`;
`shell/src-tauri/src/lib.rs:713`). Read-aloud starts after an answer exists
(`shell/src-tauri/src/tts.rs:472`, `:536`), and the sidecar answers one
`session.ask` at a time (`src/app/interfaces/sidecar/server.py:1200`, `:1225`).
There is no realtime transport, continuous listening, barge-in or cloud streaming
TTS in the tree:

```text
$ rg -n -i "livekit|resemble" shell/src-tauri/src src/app pyproject.toml shell/ui/src | wc -l
       0
```

**The decision:** use a LiveKit room and a Python LiveKit Agents worker as the
live voice layer. The shell joins as the desktop client and keeps PTT, capture and
meetings; the worker uses Resemble AI's streaming WebSocket TTS through the
official `livekit.plugins.resemble` plugin, while STT stays local through an
adapter to the existing Whisper/Parakeet path. The existing sidecar brain stays
the source of tools, memory and citations, exposed to the agent rather than
copied into a second brain. Live conversation is explicitly started, offline
mode refuses it, and the PTT/local path stays the fallback.

## 2. Motivation

- **A conversation is not twelve separate holds.** The current PTT flow captures
  one complete take before any decode (`voice.rs:55-208`), so the user cannot ask
  a follow-up while the answer is being spoken without pressing the chord again.
  The cost is a context switch on every turn.
- **The answer is silent until it is finished.** `speak_answer` runs on a
  completed answer (`tts.rs:472-536`); a live turn needs first audio while the
  model is still writing, otherwise the latency reads as a broken assistant.
- **Local STT is already good enough; cloud STT would add cost and privacy
  loss.** The existing Mac path measured RTF ~0.06 on the benchmark PRD; what is
  missing is continuous VAD/turn detection and a streaming lifecycle, not a
  cloud recognizer.
- **LiveKit gives transport, echo control and interruption primitives that a
  native-only rewrite would have to rebuild.** The Python agent worker fits the
  existing sidecar language, and an official Resemble plugin exists.
- **Resemble WebSocket streaming is a Business-plan feature.** That is a real
  dependency and cost, so the voice output has a local Kokoro fallback and the
  live feature stays opt-in.

## 3. Scope

### In

1. A LiveKit-mediated live-conversation worker in Python that runs beside the
   existing sidecar and uses `livekit.plugins.resemble` for Resemble streaming
   TTS (WebSocket on Business plans; REST smoke fallback allowed).
2. A local STT adapter that sends endpointed utterance audio to the existing
   local Whisper/Parakeet path; no microphone audio goes to cloud STT.
3. A bridge that lets the agent call the existing Ruoxi brain services for
   tools, memory, capture context and citation guard, with multi-turn history.
4. An explicit live-session lifecycle in the panel: start, stop, mic state,
   thinking/speaking state, and barge-in that stops playback, discards late TTS
   chunks and aborts the turn.
5. Configuration and privacy gates: only `ws://`/`wss://` LiveKit URLs,
   required LiveKit + Resemble credentials, secrets never logged, and offline
   mode refuses cloud live conversation.
6. Phase 0 spike under `spikes/livekit-voice/` plus guardrail tests for the
   configuration contract; later requirements wire the shipping UI.

### Out

- Always-on wake-word listening; explicit session start keeps the microphone
  indicator and privacy choice visible.
- Cloud STT or speech-to-speech realtime models; local STT remains the choice
  for v1, and provider realtime models would weaken offline/tool/citation
  control.
- Replacing PTT, meeting recording, or capture; those stay on the existing
  paths and yield the microphone while a live session owns it.
- Windows/Linux audio clients and multi-user/remote room support; this is for
  the owner's Mac desktop app.
- Training or cloning voices; the voice UUID is an account setting, not a
  product surface in this RFC.

## 4. Detailed Design

### 4.1 What the system does today

| Claim | Where |
| --- | --- |
| PTT records a bounded take into a `Vec<f32>` and transcribes after stop | `shell/src-tauri/src/voice.rs:55-208` |
| The transcription is sent as one `session.ask` | `shell/src-tauri/src/lib.rs:713-745` |
| TTS speaks an already complete answer (or panel button request) | `shell/src-tauri/src/tts.rs:472-536` |
| The sidecar answers `session.ask` and cancels through `session.abort` | `src/app/interfaces/sidecar/server.py:1200-1225` |
| No LiveKit, Resemble or WebSocket voice code exists in the app | command in §1 (`0`) |

### 4.2 The decision

**Use LiveKit Agents with the official Resemble plugin and a local STT adapter.**

| Option | Cost | Why rejected |
| --- | --- | --- |
| Native Rust/Python streaming loop only | Build WebRTC/AEC/turn detection and room state from scratch | Slower path to a working live loop; LiveKit already supplies transport, audio processing and interruption primitives, and the spike can still be removed if latency fails |
| Cloud STT alongside cloud TTS | Extra vendor, audio upload, per-minute cost, weaker offline story | Local STT already clears the real-time factor target and is enough for endpointed turns |
| Realtime speech-to-speech provider (e.g. Realtime API) | Best raw latency, but model-specific session protocol | Loses local STT/offline control and makes existing tools, memory and citation guard harder to preserve |
| Direct Resemble WebSocket from Rust without LiveKit | No room/SFU dependency | Reimplements audio track handling, echo control and interruption lifecycle; can still be a fallback if LiveKit client integration fails |
| LiveKit only as always-on listener | Lowest friction | Violates the visible-mic/explicit-session privacy boundary and offline default |

### 4.3 Measurement protocol

Measure on the reference Mac against a scripted 5-turn conversation and a fixed
Resemble voice UUID. Capture per-turn timestamps and report medians over 5 runs:

- `stt_ms`: endpoint → local final transcript;
- `llm_first_token_ms`: transcript → first text token from the existing brain;
- `tts_first_chunk_ms`: first token → first Resemble audio frame (WebSocket);
- `interruption_ms`: user speech onset → output silence and turn aborted;
- config guard tests pass without network access.

Targets: `stt_ms` ≤ 500 ms, `tts_first_chunk_ms` ≤ 800 ms, `interruption_ms` ≤
200 ms, and no cloud request while offline mode is on. The Northstar command is
named in the PRD; the Phase 0 spike measures `RESEMBLE` and LiveKit connectivity
before UI integration.

### 4.4 Packaging

The Phase 0 spike lives under `spikes/livekit-voice/` and is not shipped. Its
dependencies are separate from the app (`requirements.txt`: `livekit-agents[resemble]~=1.8`,
`livekit-plugins-silero`). A shipping implementation adds optional sidecar/live
dependencies only after the spike passes; the Rust shell gains no new crate for
Phase 0. Resemble credentials and LiveKit credentials live in the user's
environment/Keychain, never in the repo or sidecar logs.

### 4.5 Rollback

Delete `spikes/livekit-voice/`, remove the later agent extra, or leave the
`live_conversation` setting at its default `false`. PTT, capture, meetings and
local Kokoro read-aloud are unchanged and remain the fallback; offline mode
refuses the cloud path before any connection is opened.

## 5. Interfaces and data structures

Phase 0 (`spikes/livekit-voice/config.py`):

- `LIVEKIT_URL` (`ws://` or `wss://`), `LIVEKIT_API_KEY`, `LIVEKIT_API_SECRET`
- `RESEMBLE_API_KEY`, `RESEMBLE_VOICE_UUID`
- `RESEMBLE_SAMPLE_RATE` (8000–96000, default 24000), `RESEMBLE_PRECISION`
  (`PCM_16|PCM_24|PCM_32|MULAW`, default `PCM_16`), `RESEMBLE_OUTPUT_FORMAT`
  (`wav|mp3`, default `wav`)
- `RUOXI_LIVE_PHRASE` (Phase 0 smoke text)
- `LiveVoiceConfig.public_summary()` returns redacted fields only; `repr=False`
  keeps secrets out of dataclass repr.
- `ConfigError` messages name the missing/invalid variable, never its value.

Shipping (to be added by PRD requirements):

- Settings key `live_conversation.enabled` default `false`; offline mode refuses
  start.
- LiveKit data-channel/UI events: `live:state`, `live:transcript`, `live:speaking`,
  `live:aborted`, `live:error` (names to be pinned when R2 lands).
- Resemble streams through `livekit.plugins.resemble.TTS` in streaming mode;
  generation/cancellation discards late frames after barge-in.

## 6. Risks and failure modes

- **Tauri webview background audio:** WebKit may suspend microphone or audio
  playback when the panel collapses/minimizes. Verify in R2; fall back to a
  hidden connection window or a native LiveKit client if it suspends.
- **Resemble Business dependency:** WebSocket streaming returns `Unauthorized`
  on lower plans. Keep REST smoke mode and local Kokoro fallback; surface the
  refusal in words.
- **Echo loop:** assistant audio enters the microphone. Use LiveKit/WebRTC AEC
  where available and keep a half-duplex fallback; barge-in must never fire on
  our own TTS.
- **Duplicate brain:** the agent must not grow its own memory/tool/citation
  logic. Extract shared brain services or call them through a bridge in R4.
- **Privacy:** live cloud turns send answer text to Resemble and room metadata
  to LiveKit. Offline mode must refuse before connecting; never log keys/audio.
- **Latency tail:** network TTS first chunk can exceed the target; log per-turn
  timings and fall back to local Kokoro rather than adding silent retries.

## 7. Open questions

- LiveKit Cloud dev project or a local/self-hosted LiveKit server for shipping?
- Tauri JS SDK in the webview vs native Swift/Rust LiveKit client for reliable
  background audio?
- Which local STT bridge transport is smallest: a localhost HTTP endpoint in the
  Rust shell, a Unix socket, or a shared library call?
- Is Resemble Business pricing acceptable for expected live usage, or is the
  HTTP streaming fallback enough for v1?
- Should live turns attach the current capture/live-context by default or only
  on explicit request?

## 8. Dependencies

- Existing local STT path (`voice.rs`, Whisper/Parakeet) and brain sidecar
  (`server.py`, tools/memory/citation guard).
- `livekit-agents[resemble]~=1.8` and `livekit-plugins-silero` (spike only).
- Resemble AI API key and voice UUID; WebSocket streaming needs a Business plan.
- LiveKit project credentials and a room; later: Keychain storage and Settings
  fields.

## 9. Acceptance mapping

| RFC section | Decision | PRD requirement | Gate |
| --- | --- | --- | --- |
| §4.2 Resemble via LiveKit plugin | Resemble streaming TTS through `livekit.plugins.resemble` | R2 | PRD gate for live room round-trip |
| §4.1 Local STT stays local | Custom local STT adapter, no cloud STT | R3 | PRD gate for local STT bridge |
| §4.2 Existing brain remains source | Shared brain/tool bridge, multi-turn | R4 | PRD gate for brain bridge |
| §4.2 Barge-in | Stop playback, discard late chunks, abort turn | R5 | PRD gate for barge-in |
| §4.5 Rollback/offline | Config guard + offline refusal | R1/R6 | `uv run pytest -q tests/unit/test_live_voice_config.py` |
| §4.3 Measurement | Latency timings and targets | Northstar | PRD northstar command |

## 10. Milestone alignment

Post-M3, on the shipped PTT/capture/meeting app. This introduces a new voice
surface; it must not block or regress PTT, meeting capture or offline mode. The
Phase 0 spike de-risks LiveKit + Resemble connectivity before any PRD
requirement is scheduled.

## 11. Changelog

- 2026-12-31 — RFC written with PRD `docs/prd/live-conversation.md` and the
  Phase 0 `spikes/livekit-voice/` scaffold.
