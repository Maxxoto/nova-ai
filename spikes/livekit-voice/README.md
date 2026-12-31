# LiveKit + Resemble live-voice spike

Phase 0 proof for `docs/prd/live-conversation.md` and RFC-0034. It is a spike,
not the shipping path: PTT, capture and meetings stay untouched.

## What this proves first

1. A LiveKit Agents Python worker joins a room.
2. Resemble AI streams synthesized audio into the room through the official
   `livekit.plugins.resemble` plugin.
3. Configuration requires both LiveKit credentials and Resemble credentials,
   accepts only `ws://` or `wss://` LiveKit URLs, and refuses offline mode.

The local STT adapter (R3) is `scripts/live_stt.py`; the existing Ruoxi brain
bridge (R4) is `scripts/live_brain.py` and is wired into `agent.py`.

## Requirements

- A LiveKit server or LiveKit Cloud project and API key/secret.
- Resemble AI API key and voice UUID. Resemble's streaming WebSocket API is
  available on Business plans and above; the LiveKit plugin can also use REST
  for a smoke check.
- Python 3.11+ and `uv`.

## Run

```bash
cd spikes/livekit-voice
uv venv .venv
source .venv/bin/activate
uv pip install -r requirements.txt
cp .env.example .env
# fill .env with real values; never commit it
python agent.py dev
```

Join the room with the LiveKit Agents playground or a small LiveKit client; the
agent speaks `RUOXI_LIVE_PHRASE` once it joins the room.

## Guardrail tests

```bash
uv run pytest -q tests/unit/test_live_voice_config.py
```

## Next steps

- R2: Tauri client joins the room, publishes microphone audio, plays the agent
  track, and survives panel minimize.
- R3: custom LiveKit STT adapter (`scripts/live_stt.py`) calls the existing
  local Rust Whisper/Parakeet path; no cloud STT. Done.
- R4: bridge existing brain tools, memory, capture context and citations to
  the agent. Done (`scripts/live_brain.py`).
- R5: barge-in stops playback, discards late Resemble chunks and aborts the turn.
  Done (`scripts/live_barge_in.py`, wired in `agent.py`).
- R6/R7: offline gate, explicit start/stop UI and screenshot evidence.

Documentation:
- https://docs.resemble.ai/voice-generation/text-to-speech/streaming-websocket
- https://docs.livekit.io/agents/models/tts/resemble
