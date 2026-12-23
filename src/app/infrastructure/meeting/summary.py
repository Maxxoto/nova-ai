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
import os
import re
from dataclasses import dataclass
from datetime import datetime
from typing import Awaitable, Callable, Sequence

from app.infrastructure.meeting.chunker import TranscriptChunk
from app.infrastructure.meeting.note import (
    CitedLine,
    MeetingDigest,
    clock,
    human_duration,
    language_line,
    languages_heard,
    transcript_text,
)
from app.infrastructure.meeting.preprocess import preprocess_transcript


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


def ground_digest(digest: MeetingDigest, chunks: Sequence[TranscriptChunk]) -> MeetingDigest:
    """Drop every line that cites a chunk the meeting's transcript does not have.

    R4 of `docs/prd/contextual-meeting-notes.md`: a decision or action item is
    accepted only when every chunk it cites exists in the transcript. One bad
    citation taints the whole line; grounded lines in the same answer survive.
    """
    known = {chunk.index for chunk in chunks}

    def kept(lines: Sequence[CitedLine]) -> tuple[CitedLine, ...]:
        return tuple(
            line for line in lines if all(index in known for index in line.cited_chunks())
        )

    return MeetingDigest(
        summary=kept(digest.summary),
        decisions=kept(digest.decisions),
        action_items=kept(digest.action_items),
    )


_DECISION_HINT = re.compile(
    r"\b(decision|decided|approved|agreed|stays? on|keeps? the)\b", re.IGNORECASE
)
_ACTION_HINT = re.compile(
    r"\b(i will|we will|i'll|can you|will fix|will check|will update|will add)\b",
    re.IGNORECASE,
)


def extractive_digest(chunks: Sequence[TranscriptChunk]) -> MeetingDigest:
    """A deterministic, citation-preserving digest of the cleaned transcript.

    The fallback used when the model cannot answer or every line it returned is
    ungrounded (R4/R6). It makes no model or network call: sentences come from
    the deterministic preprocessor, and each keeps the real chunks it was said in.
    """
    sentences = preprocess_transcript(chunks)
    known = {chunk.index for chunk in chunks}

    def cited(sentence_text: str, indexes: tuple[int, ...]) -> CitedLine:
        return CitedLine(
            text=sentence_text.strip(),
            chunk=indexes[0],
            chunks=tuple(index for index in indexes if index in known),
        )

    grounded = [
        sentence
        for sentence in sentences
        if sentence.text.strip()
        and sentence.chunks
        and all(index in known for index in sentence.chunks)
    ]
    summary = tuple(cited(s.text, s.chunks) for s in grounded[:3])
    decisions = tuple(
        cited(s.text, s.chunks)
        for s in grounded
        if _DECISION_HINT.search(s.text)
    )
    action_items = tuple(
        cited(s.text, s.chunks) for s in grounded if _ACTION_HINT.search(s.text)
    )
    return MeetingDigest(
        summary=summary, decisions=decisions, action_items=action_items
    )


def offline_mode() -> bool:
    """True when the brain was started with RFC-0009's offline kill-switch on."""
    return os.environ.get("RUOXI_OFFLINE", "").strip().lower() in ("1", "true", "yes")


async def summarize_meeting(
    context: MeetingContext,
    chunks: Sequence[TranscriptChunk],
    complete: Callable[[str], str | Awaitable[str]],
    *,
    offline: bool | None = None,
) -> MeetingDigest:
    """Ask the model once, with meeting context, and keep only grounded lines.

    R6 of `docs/prd/contextual-meeting-notes.md`: offline mode (or an explicit
    `offline=True`) returns the deterministic extractive digest immediately and
    never invokes `complete`, so no network or model call is possible.
    """
    if offline is None:
        offline = offline_mode()
    if offline:
        return extractive_digest(chunks)
    answer = complete(summary_prompt(context, chunks))
    if inspect.isawaitable(answer):
        answer = await answer
    digest = ground_digest(parse_digest(str(answer)), chunks)
    if not (digest.summary or digest.decisions or digest.action_items):
        return extractive_digest(chunks)
    return digest



def digest_params(
    digest: MeetingDigest,
    chunks: Sequence[TranscriptChunk],
    mode: str,
) -> dict[str, object]:
    """Serialize a digest the way the shell's `meeting.summarize` reply carries it.

    Each line keeps every cited chunk index and the time of its first cited
    chunk; action items also carry the owner and deadline the transcript
    stated. `language` is the front matter's language line for the chunks.
    """
    heard = {chunk.index: chunk for chunk in chunks}

    def line_params(line: CitedLine, action: bool = False) -> dict[str, object]:
        indexes = list(line.cited_chunks())
        first = heard.get(indexes[0]) if indexes else None
        item: dict[str, object] = {
            "text": line.text,
            "chunks": indexes,
            "time": clock(first.start) if first is not None else "",
        }
        if action:
            item["owner"] = line.owner
            item["deadline"] = line.deadline
        return item

    return {
        "summary": [line_params(line) for line in digest.summary],
        "decisions": [line_params(line) for line in digest.decisions],
        "action_items": [line_params(line, action=True) for line in digest.action_items],
        "mode": mode,
        "language": language_line(languages_heard(chunks)),
    }
