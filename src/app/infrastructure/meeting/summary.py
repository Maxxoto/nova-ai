"""Turn a finished meeting's context and transcript into a structured digest.

A transcript says what was spoken; it does not by itself say which meeting this
was, what rule started it, how long it ran, in which language, from which audio
sources, or which project terms the speakers use. R3 of
`docs/prd/contextual-meeting-notes.md` requires the brain to pass that meeting
context into the summary request and return Summary, Decisions and Action items,
with the owner and deadline the transcript stated for each action.

This module is pure apart from the injected model seam (`complete`): the caller
supplies the one model call, and parsing is deterministic.
"""

from __future__ import annotations

import inspect
import json
import re
from dataclasses import dataclass
from datetime import datetime
from typing import Awaitable, Callable, Sequence

from app.infrastructure.meeting.chunker import TranscriptChunk
from app.infrastructure.meeting.note import (
    CitedLine,
    MeetingDigest,
    human_duration,
    language_line,
    languages_heard,
    transcript_text,
)


@dataclass(frozen=True)
class MeetingContext:
    """What the summarizer knows about the meeting besides its transcript."""

    title: str
    rule: str
    started: datetime
    duration_seconds: float
    language: str = ""
    sources: tuple[str, ...] = ()
    keyterms: tuple[str, ...] = ()


def _sources(context: MeetingContext, chunks: Sequence[TranscriptChunk]) -> list[str]:
    if context.sources:
        return list(dict.fromkeys(source.strip() for source in context.sources if source.strip()))
    return list(
        dict.fromkeys(
            chunk.source.strip() for chunk in chunks if chunk.source.strip()
        )
    )


def summary_prompt(
    context: MeetingContext,
    chunks: Sequence[TranscriptChunk],
) -> str:
    """The prompt the brain sends the configured model for one meeting."""
    sources = _sources(context, chunks)
    language = context.language.strip() or language_line(languages_heard(chunks))
    keyterms = ", ".join(term.strip() for term in context.keyterms if term.strip())
    lines = [
        "Summarize a finished meeting for the note the user will re-read.",
        "Use only facts stated in the transcript. Every Summary, Decision and Action item "
        "must cite the transcript chunk index or indexes it came from.",
        "Name the owner and deadline of an action item whenever the transcript states "
        "them; leave them empty when the transcript does not state them.",
        "",
        "Meeting context:",
        f"- Title: {context.title.strip()}",
        f"- Rule: {context.rule.strip()}",
        f"- Date: {context.started.date().isoformat()}",
        f"- Duration: {human_duration(context.duration_seconds)}",
        f"- Language: {language}",
        f"- Sources: {', '.join(sources) if sources else '(none)'}",
        f"- Keyterms: {keyterms or '(none)'}",
        "",
        "Transcript:",
        transcript_text(chunks),
        "",
        'Return only one JSON object: {"summary": [...], "decisions": [...], '
        '"action_items": [...]}.',
        'Each item is {"text": "...", "chunks": [chunk indexes]}; action items '
        'also carry "owner" and "deadline" when the transcript states them.',
    ]
    return "\n".join(lines)


def _json_object(answer: str) -> dict[str, object]:
    text = answer.strip()
    if text.startswith("```"):
        text = re.sub(r"^```[A-Za-z0-9_-]*\s*", "", text)
        text = re.sub(r"\s*```$", "", text)
    if not text.startswith("{"):
        start = text.find("{")
        end = text.rfind("}")
        if start == -1 or end < start:
            raise ValueError("meeting summary answer is not a JSON object")
        text = text[start : end + 1]
    try:
        data = json.loads(text)
    except json.JSONDecodeError as exc:
        raise ValueError(f"meeting summary answer is not JSON: {exc}") from exc
    if not isinstance(data, dict):
        raise ValueError("meeting summary answer must be a JSON object")
    return data


def _item(raw: object, section: str) -> CitedLine:
    if not isinstance(raw, dict):
        raise ValueError(f"{section} item must be an object")
    text = str(raw.get("text") or "").strip()
    if not text:
        raise ValueError(f"{section} item has no text")
    cited = raw.get("chunks")
    if isinstance(cited, list):
        chunks = tuple(int(index) for index in cited)
    elif "chunk" in raw:
        chunks = (int(raw["chunk"]),)
    else:
        chunks = ()
    if not chunks:
        raise ValueError(f"{section} item cites no transcript chunk")
    return CitedLine(
        text=text,
        chunk=chunks[0],
        owner=str(raw.get("owner") or "").strip(),
        deadline=str(raw.get("deadline") or "").strip(),
        chunks=chunks,
    )


def _section(data: dict[str, object], key: str) -> tuple[CitedLine, ...]:
    raw = data.get(key, [])
    if raw is None:
        return ()
    if not isinstance(raw, list):
        raise ValueError(f"meeting summary `{key}` must be a list")
    return tuple(_item(item, key) for item in raw)


def parse_digest(answer: str) -> MeetingDigest:
    """Parse the model's JSON answer into the three cited sections."""
    data = _json_object(answer)
    return MeetingDigest(
        summary=_section(data, "summary"),
        decisions=_section(data, "decisions"),
        action_items=_section(data, "action_items"),
    )


async def summarize_meeting(
    context: MeetingContext,
    chunks: Sequence[TranscriptChunk],
    complete: Callable[[str], str | Awaitable[str]],
) -> MeetingDigest:
    """Ask the model once, with meeting context, and parse its structured digest."""
    answer = complete(summary_prompt(context, chunks))
    if inspect.isawaitable(answer):
        answer = await answer
    return parse_digest(str(answer))
