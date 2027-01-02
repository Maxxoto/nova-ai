"""Phase 0 LiveKit Agents spike for Ruoxi live conversation.

This scaffold proves two pieces first:
- a LiveKit Agents Python worker joins a room;
- Resemble AI streams TTS audio into the room through the official plugin.

Local STT (R3) and the existing Ruoxi brain bridge (R4) live in
``scripts/live_stt.py`` and ``scripts/live_brain.py``. Do not treat this spike
as the product path.
"""

from __future__ import annotations

import asyncio
import json
import logging
import sys
from pathlib import Path

from livekit.agents import Agent, AgentSession, JobContext, WorkerOptions, cli
from livekit.plugins import resemble, silero

from config import LiveVoiceConfig, load

# The shipping local STT adapter lives beside the other repo scripts so the
# spike and the app worker share the one path to the Rust Whisper/Parakeet
# bridge (R3 of docs/prd/live-conversation.md).
sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from live_barge_in import (  # noqa: E402
    BargeInController,
    GatedTts,
    install_barge_in,
)
from live_brain import SidecarBrainClient, build_live_llm  # noqa: E402
from live_events import (  # noqa: E402
    DATA_TOPIC,
    agent_state_event,
    conversation_item_event,
    encode_event,
    transcript_event,
)
from live_stt import build_live_stt  # noqa: E402

LOGGER = logging.getLogger("ruoxi.live.spike")


class RuoxiSmokeAgent(Agent):
    """Live voice agent: the sidecar brain owns tools, memory and citations."""

    def __init__(self, phrase: str) -> None:
        super().__init__(
            instructions=(
                "You are Ruoxi in a live voice conversation. Keep replies short. "
                "The existing sidecar brain owns tools, memory, capture context "
                "and citation guard; never invent citations."
            )
        )
        self.phrase = phrase


def _tts(config: LiveVoiceConfig) -> resemble.TTS:
    # Official LiveKit plugin. Streaming uses the Resemble WebSocket API, which
    # needs a Business plan; on other plans it answers 404. Use the plugin's
    # REST chunked mode (synthesize) so a smoke test works on any plan.
    # The installed plugin accepts only api_key, voice_uuid, model, tokenizer,
    # sample_rate, http_session and use_streaming (not the config's
    # precision/output_format knobs).
    return resemble.TTS(
        api_key=config.resemble_api_key,
        voice_uuid=config.resemble_voice_uuid,
        sample_rate=config.resemble_sample_rate,
        use_streaming=False,
    )


async def entrypoint(ctx: JobContext) -> None:
    # `load()` refuses offline mode itself (explicit flag and RUOXI_OFFLINE)
    # before `ctx.connect()` can open any LiveKit connection.
    config = load()
    LOGGER.info("live spike starting: %s", config.public_summary())

    await ctx.connect()
    # R4: one persistent sidecar process across the live session, so every
    # spoken turn runs through the existing brain (tools, memory, capture
    # context, citation guard) and keeps the multi-turn thread.
    brain = SidecarBrainClient()
    add_shutdown = getattr(ctx, "add_shutdown_callback", None)
    if callable(add_shutdown):
        add_shutdown(brain.aclose)
    # R5: a barge-in while Ruoxi speaks stops playback within 200 ms, drops
    # queued and late TTS chunks, and aborts the active sidecar turn.
    barge_in = BargeInController(abort_turn=brain.abort)
    session = AgentSession(
        vad=silero.VAD.load(),
        # R3: endpointed turns go through the local Rust Whisper/Parakeet
        # bridge, never a cloud STT provider.
        stt=build_live_stt(),
        llm=build_live_llm(brain),
        tts=GatedTts(_tts(config), barge_in),
    )
    install_barge_in(session, barge_in)

    pending_publishes: set[asyncio.Task[None]] = set()

    def publish_event(payload: dict | None) -> None:
        if not payload:
            return
        room = getattr(ctx, "room", None)
        participant = getattr(room, "local_participant", None)
        if participant is None:
            return
        try:
            task = asyncio.create_task(
                participant.publish_data(encode_event(payload), reliable=True, topic=DATA_TOPIC)
            )
        except Exception:  # noqa: BLE001 - transcript bridge must not break audio
            return
        pending_publishes.add(task)

        def _done(done: asyncio.Task[None]) -> None:
            pending_publishes.discard(done)
            try:
                done.result()
            except Exception:  # noqa: BLE001
                pass

        task.add_done_callback(_done)

    session.on(
        "user_input_transcribed",
        lambda event: publish_event(transcript_event(event)),
    )
    session.on(
        "conversation_item_added",
        lambda event: publish_event(conversation_item_event(getattr(event, "item", None))),
    )
    session.on(
        "agent_state_changed",
        lambda event: publish_event(agent_state_event(event)),
    )
    try:
        await session.start(room=ctx.room, agent=RuoxiSmokeAgent(config.smoke_phrase))
        await session.say(config.smoke_phrase)
    except BaseException:
        await brain.aclose()
        raise
    # The sidecar stays open for the whole session; the shutdown callback
    # above closes it when the job ends, not when the smoke phrase finishes.


if __name__ == "__main__":
    cli.run_app(WorkerOptions(entrypoint_fnc=entrypoint))
