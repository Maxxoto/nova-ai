---
feature: live-conversation
branch: feat/live-conversation
base: stage
rfc: docs/rfc/RFC-0034-live-conversation.md
surface: shell
visual: true
order: 250
depends: []
---

# Live conversation

- **Owner:** Maxxoto
- **Status:** Implemented (2027-01-02) — 7/7 requirements ticked, awaiting review in [#376](https://github.com/Maxxoto/nova-ai/pull/376)
- **Refs:** `shell/src-tauri/src/voice.rs:55-208` (PTT records one take then transcribes) ·
  `shell/src-tauri/src/lib.rs:713-745` (`run_ptt_transcription` sends one `session.ask`) ·
  `shell/src-tauri/src/tts.rs:472-536` (read-aloud starts from a completed answer) ·
  `src/app/interfaces/sidecar/server.py:1200-1225` (`session.ask` / `session.abort`) ·
  `spikes/livekit-voice/README.md` · RFC-0034

## 1. Problem

Voice is still one question per key hold. The shell records a complete take into a
`Vec<f32>` (`voice.rs:55-208`) and only then transcribes it; the answer is spoken
only after it is complete (`tts.rs:472-536`). A person cannot ask a follow-up
while Ruoxi is talking, cannot interrupt a wrong answer, and cannot use tools or
memory in a natural spoken back-and-forth without pressing PTT for every turn.

There is no live audio path in the app:

```text
$ rg -n -i "livekit|resemble" shell/src-tauri/src src/app pyproject.toml shell/ui/src | wc -l
       0
```

The cost is a context switch on every turn and a silent wait before speech, even
though local STT already has the speed for real-time turns and the existing
brain already owns tools, memory and citations.

## 2. Solution

Add an explicit **Live conversation** session: the Tauri shell joins a LiveKit
room, a Python LiveKit Agents worker runs beside the existing sidecar with
Silero VAD/turn detection, a local STT adapter calls the existing Whisper/Parakeet
path, the existing brain remains the tool/memory/citation authority, and Resemble
AI streams synthesized audio through its WebSocket TTS API (via the official
`livekit.plugins.resemble` plugin). Starting a session is opt-in, offline mode
refuses the cloud path, and the existing PTT/local Kokoro path remains the
fallback.

| Rejected | Reason |
| --- | --- |
| Native-only streaming rewrite | Rebuilds WebRTC transport, audio processing and interruption lifecycle that LiveKit already provides; the spike can still prove whether LiveKit is worth keeping |
| Cloud STT | Sends microphone audio out and adds a second vendor; local STT already meets the speed target for endpointed turns |
| Speech-to-speech realtime model | Lowest latency but loses local STT/offline control and makes existing tools, memory and citation guard harder to preserve |
| Always-on listening | Violates the visible-mic and explicit-session privacy boundary; live conversation starts only when the person asks |
| Replacing PTT | PTT is deterministic and works offline; live conversation is additive |

## Northstar

- **Metric:** Count of the feature's six shipped guarantees that hold: configuration requires LiveKit and Resemble WebSocket credentials and refuses offline mode, the Tauri client joins a LiveKit room and exchanges audio, local STT serves final transcripts without cloud STT, the agent calls the existing brain tools/memory/citations across turns, barge-in silences playback and aborts the turn, and the UI shows an explicit live session with a captured screenshot
- **Command:** `bash scripts/northstar/live-conversation.sh` → one number on stdout, exit 0 only when the count equals the target
- **Target:** 6
- **Last measured:** 6 — 2027-01-02

## 3. Requirements

- [x] R1 — When live conversation starts, the configuration shall require `LIVEKIT_URL` (`ws://` or `wss://`), LiveKit credentials, `RESEMBLE_API_KEY`, and `RESEMBLE_VOICE_UUID`, and shall refuse to start while offline mode is on.
  - Serves: "no cloud credentials or offline gate exist for live turns."
  - Gate: `uv run pytest -q tests/unit/test_live_voice_config.py` → `6 passed`
  - Evidence: `docs/evidence/2026-12-31/live-conversation/R1.md`
- [x] R2 — When a live session starts, the Tauri client shall join the configured LiveKit room, publish microphone audio, play the agent track, and keep audio alive while the panel is collapsed or minimized.
  - Serves: "a live session needs two-way audio without breaking the panel."
  - Gate: `cd shell/ui && pnpm exec playwright test tests/live-conversation.spec.ts` → `1 passed`
  - Evidence: `docs/evidence/2026-12-31/live-conversation/R2.md`
- [x] R3 — When the user ends a spoken turn, the agent shall transcribe it through the existing local Whisper/Parakeet path using a LiveKit STT adapter, and shall not send microphone audio to any cloud STT provider.
  - Serves: "live turns must keep local STT and the offline/mic privacy promise."
  - Gate: `uv run pytest -q tests/unit/test_live_stt_bridge.py` → `1 passed`
  - Evidence: `docs/evidence/2026-12-31/live-conversation/R3.md`
- [x] R4 — When the agent answers a live turn, it shall use the existing sidecar brain for tools, memory, capture context and citation guard, and shall keep multi-turn context across the session.
  - Serves: "the live agent must not become a second brain with missing citations."
  - Gate: `uv run pytest -q tests/unit/test_live_brain_bridge.py` → `1 passed`
  - Evidence: `docs/evidence/2026-12-31/live-conversation/R4.md`
- [x] R5 — When the user speaks while Ruoxi is speaking, playback shall stop within 200 ms, queued and late Resemble audio chunks shall be discarded, and the active turn shall be aborted.
  - Serves: "a live assistant must be interruptible without hearing stale audio."
  - Gate: `uv run pytest -q tests/unit/test_live_barge_in.py` → `1 passed`
  - Evidence: `docs/evidence/2026-12-31/live-conversation/R5.md`
- [x] R6 — While offline mode is on, live conversation shall not open a LiveKit or Resemble connection, and the panel shall show an explicit live-session state with a visible stop control.
  - Serves: "cloud voice must never silently run in offline mode."
  - Gate: `uv run pytest -q tests/unit/test_live_voice_config.py -k offline` → `1 passed`
  - Evidence: `docs/evidence/2026-12-31/live-conversation/R6.md`

## 4. Visual

- [x] R7 — The PRD shall show the panel in an active live-conversation state with its stop control.
  - Serves: a visible change nobody can review in a screenshot
  - Gate: `test -s docs/evidence/2026-12-31/live-conversation/ui-live-conversation.png` → exit 0
  - Evidence: `docs/evidence/2026-12-31/live-conversation/R7.md`

![The result panel in an active live conversation state](docs/evidence/2026-12-31/live-conversation/ui-live-conversation.png)

## 5. Out of scope

- Always-on wake-word listening or background always-open microphone.
- Cloud STT, speech-to-speech realtime models, or replacing local Whisper/Parakeet.
- Replacing PTT, capture, meetings, or local Kokoro read-aloud.
- Windows/Linux clients and multi-device rooms.
- Voice cloning or voice training; Resemble voice selection stays an account setting.

## 6. History

- 2026-12-31 — PRD written with RFC-0034 and the Phase 0 `spikes/livekit-voice/` scaffold.
- 2026-12-31 — Verified R1: the LiveKit/Resemble config guardrails and offline refusal pass
  the six-test gate.
- 2026-12-31 — Verified R2: the shell's live-session lifecycle spawns the room client,
  pipes microphone audio (48 kHz PCM16) to it and plays the agent track, while the panel
  starts/stops it and collapse never ends it; the Playwright gate passes.
- 2026-12-31 — Verified R3: the LiveKit STT adapter resamples endpointed room audio to
  16 kHz mono and transcribes through the local Rust Whisper/Parakeet bridge, with no
  cloud STT provider, network call or cloud credential reaching the bridge.
- 2026-12-31 — Verified R4: a persistent sidecar bridge exposes the existing brain as a
  LiveKit LLM adapter, so live turns run through its tools, memory, capture lookup and
  citation guard and keep multi-turn context across the session; the brain-bridge gate
  passes.
- 2026-12-31 — Verified R5: a barge-in controller stops playback within the 200 ms budget
  without waiting for the sidecar abort, clears the queued audio and gates late Resemble
  TTS chunks by turn generation, and sends `session.abort` so the active turn ends
  aborted; the barge-in gate passes.
- 2026-12-31 — Verified R6: offline mode is refused before any LiveKit or Resemble
  connection in the worker, client, shell and panel, turning offline on stops an active
  session, and the panel shows the explicit live-session state with its visible Stop
  control; the offline gate passes.
- 2026-12-31 — Verified R7: the panel in an active live-conversation state with its visible
  Stop control is captured in both themes at
  `docs/evidence/2026-12-31/live-conversation/ui-live-conversation.png` by the new
  `live-conversation` capture group, and the image gate passes.
- 2027-01-02 — Measured the northstar at 6/6 (`bash scripts/northstar/live-conversation.sh`
  → `6`, exit 0), adding the missing measurement script the section named, and linked the
  R4 evidence file the ticked box omitted · evidence: docs/evidence/2027-01-02/live-conversation/northstar.md
