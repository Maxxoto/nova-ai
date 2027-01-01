"""Phase 0 LiveKit Agents spike for Ruoxi live conversation.

This scaffold proves two pieces first:
- a LiveKit Agents Python worker joins a room;
- Resemble AI streams TTS audio into the room through the official plugin.

Local STT and the existing Ruoxi brain bridge are added in R3/R4 of
``docs/prd/live-conversation.md``. Do not treat this spike as the product path.
"""

from __future__ import annotations

import logging
import os

from livekit.agents import Agent, AgentSession, JobContext, WorkerOptions, cli
from livekit.plugins import resemble, silero

from config import LiveVoiceConfig, load

LOGGER = logging.getLogger("ruoxi.live.spike")


class RuoxiSmokeAgent(Agent):
    """Phase 0 agent: says the configured smoke phrase with the Resemble voice."""

    def __init__(self, phrase: str) -> None:
        super().__init__(
            instructions=(
                "You are Ruoxi's live voice spike. Keep replies short. "
                "The parking-lot brain bridge owns tools and citations later."
            )
        )
        self.phrase = phrase


def _tts(config: LiveVoiceConfig) -> resemble.TTS:
    # Official LiveKit plugin. On a Resemble Business plan it uses the streaming
    # WebSocket endpoint; otherwise it can fall back to REST for a smoke check.
    return resemble.TTS(
        api_key=config.resemble_api_key,
        voice_uuid=config.resemble_voice_uuid,
        sample_rate=config.resemble_sample_rate,
        precision=config.resemble_precision,
        output_format=config.resemble_output_format,
    )


async def entrypoint(ctx: JobContext) -> None:
    offline = os.environ.get("RUOXI_OFFLINE", "0") == "1"
    config = load(offline=offline)
    LOGGER.info("live spike starting: %s", config.public_summary())

    await ctx.connect()
    session = AgentSession(
        vad=silero.VAD.load(),
        tts=_tts(config),
        # R3: replace with a custom STT adapter that calls the existing local
        # Whisper/Parakeet path so no microphone audio goes to a cloud STT.
        # R4: add the LLM adapter/tool bridge that calls the existing sidecar
        # brain services (memory, capture lookup, citation guard).
    )
    await session.start(room=ctx.room, agent=RuoxiSmokeAgent(config.smoke_phrase))
    await session.say(config.smoke_phrase)


if __name__ == "__main__":
    cli.run_app(WorkerOptions(entrypoint_fnc=entrypoint))
