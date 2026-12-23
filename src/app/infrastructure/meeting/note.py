"""Render the note a meeting owes: what was decided, and where it was said.

A meeting keeps its transcript as provenance (`meeting_session::TRANSCRIPT_FILE`),
but a transcript is a wall of text nobody re-reads. So when a call ends the
transcript is read once through a model seam and the answer is rendered as one
markdown document: YAML front matter that names when the meeting was, how long it
ran and which rule matched, then Summary, Decisions and Action items.

Every line of those sections carries the transcript line it came from, so a reader
can check the note against what was said instead of trusting a summary. `L<n>`
citations are the `index` field of the line in `transcript.jsonl`; the time next to
it is where that line sits in the call.

Rendering is pure and deterministic — the model is asked once (`MeetingNoteWriter`),
the citations it answers with are checked against the transcript that exists, and a
note citing a line nobody heard is refused rather than written. Where the note goes
(the vault, the day's note, the append) is `meeting.writer.VaultNoteWriter`.
"""

from __future__ import annotations

from dataclasses import dataclass
from datetime import datetime
from typing import Callable, Sequence

from app.infrastructure.meeting.chunker import TranscriptChunk

#: How a citation reads: the transcript line's index and its place in the call.
CITATION = "[chunk {index} · {start}]"
#: What a section says when the model found nothing for it.
NOTHING_NOTED = "_None noted._"
#: What the front matter says when no transcript line named its language.
UNKNOWN_LANGUAGE = "unknown"
#: What the front matter says when the windows did not agree on one language.
MIXED_LANGUAGE = "mixed"
#: The mark a mixed-language meeting carries above its sections.
MIXED_LANGUAGE_NOTE = (
    "> This meeting mixed languages ({languages}): each window was transcribed on "
    "its own, so a fluent line may be in the wrong language."
)


def clock(seconds: float) -> str:
    """A position in the call as `mm:ss`, or `h:mm:ss` past the first hour."""
    total = max(0, int(round(seconds)))
    hours, rest = divmod(total, 3600)
    minutes, secs = divmod(rest, 60)
    if hours:
        return f"{hours}:{minutes:02d}:{secs:02d}"
    return f"{minutes:02d}:{secs:02d}"


def human_duration(seconds: float) -> str:
    """How long the meeting ran, the way a person would say it out loud."""
    total = max(0, int(round(seconds)))
    hours, rest = divmod(total, 3600)
    minutes, secs = divmod(rest, 60)
    if hours:
        return f"{hours}h {minutes:02d}m {secs:02d}s"
    if minutes:
        return f"{minutes}m {secs:02d}s"
    return f"{secs}s"


def citation(chunk: TranscriptChunk) -> str:
    """Where in the transcript one line sits, ready to quote in the note."""
    return CITATION.format(index=chunk.index, start=clock(chunk.start))


@dataclass(frozen=True)
class MeetingMeta:
    """What the front matter needs: which meeting, which rule, how long."""

    meeting_id: str
    rule: str
    started: datetime
    duration_seconds: float


@dataclass(frozen=True)
class CitedLine:
    """One note line and the transcript line it was read from."""

    text: str
    chunk: int
    #: Who owns an action item, when the transcript named one.
    owner: str = ""
    #: When an action item is due, when the transcript stated it.
    deadline: str = ""
    #: Every chunk the line cites, when a sentence spans several windows.
    chunks: tuple[int, ...] = ()

    def cited_chunks(self) -> tuple[int, ...]:
        """Every transcript chunk this line cites, once, in order."""
        return tuple(dict.fromkeys((self.chunk, *self.chunks)))


def _commitment(line: CitedLine) -> str:
    """The owner/deadline suffix an action item carries, when stated."""
    parts: list[str] = []
    if line.owner.strip():
        parts.append(f"owner: {line.owner.strip()}")
    if line.deadline.strip():
        parts.append(f"deadline: {line.deadline.strip()}")
    return f" ({'; '.join(parts)})" if parts else ""


@dataclass(frozen=True)
class MeetingDigest:
    """The model's answer for one meeting, as the three sections of the note."""

    summary: Sequence[CitedLine] = ()
    decisions: Sequence[CitedLine] = ()
    action_items: Sequence[CitedLine] = ()


#: The note's sections in order: heading, then the digest attribute behind it.
SECTIONS = (
    ("Summary", "summary"),
    ("Decisions", "decisions"),
    ("Action items", "action_items"),
)


def source_label(chunk: TranscriptChunk) -> str:
    """The source/speaker labels a window carries into the summary input."""
    labels: list[str] = []
    source = chunk.source.strip()
    if source:
        labels.append(f"source: {source}")
    speaker = chunk.speaker.strip()
    if speaker:
        labels.append(f"speaker: {speaker}")
    return f"[{', '.join(labels)}] " if labels else ""


def transcript_text(chunks: Sequence[TranscriptChunk]) -> str:
    """The transcript as the model reads it: one cited line per chunk, in order."""
    return "\n".join(
        f"{citation(chunk)} {source_label(chunk)}{chunk.text.strip()}"
        for chunk in chunks
        if chunk.text.strip()
    )


def languages_heard(chunks: Sequence[TranscriptChunk]) -> list[str]:
    """Every language the transcript was taken in, once, in a stable order.

    An empty answer means nobody told the note: a transcript written before the
    engine reported a language, or a model with no language of its own. It is
    recorded as `unknown` rather than guessed from the text.
    """
    return sorted({chunk.language.strip() for chunk in chunks if chunk.language.strip()})


def language_line(languages: Sequence[str]) -> str:
    """The front matter's one `language:` value for what the windows reported."""
    if not languages:
        return UNKNOWN_LANGUAGE
    if len(languages) == 1:
        return languages[0]
    return f"{MIXED_LANGUAGE} ({', '.join(languages)})"


def render_note(
    meta: MeetingMeta,
    chunks: Sequence[TranscriptChunk],
    digest: MeetingDigest,
) -> str:
    """One markdown document for a finished meeting, every line a citation away."""
    heard = {chunk.index: chunk for chunk in chunks}
    languages = languages_heard(chunks)
    lines = [
        "---",
        f"date: {meta.started.date().isoformat()}",
        f"duration: {human_duration(meta.duration_seconds)}",
        f"rule: {meta.rule}",
        f"meeting: {meta.meeting_id}",
        f"language: {language_line(languages)}",
        "---",
        "",
    ]
    if len(languages) > 1:
        lines.extend((MIXED_LANGUAGE_NOTE.format(languages=", ".join(languages)), ""))
    for heading, attribute in SECTIONS:
        lines.extend((f"## {heading}", ""))
        cited = list(getattr(digest, attribute))
        if not cited:
            lines.append(NOTHING_NOTED)
        for line in cited:
            citations: list[str] = []
            for index in line.cited_chunks():
                chunk = heard.get(index)
                if chunk is None:
                    raise ValueError(
                        f"the note cites transcript line {index}, "
                        "which this meeting does not have"
                    )
                citations.append(citation(chunk))
            lines.append(
                f"- {line.text.strip()}{_commitment(line)} {' '.join(citations)}"
            )
        lines.append("")
    return "\n".join(lines).rstrip("\n") + "\n"


class MeetingNoteWriter:
    """The model seam: one transcript in, one checked note document out.

    `summarise` is the model call — the harness's LLM behind it in the shell, a
    stub in a test — and its answer is rendered only after every citation it
    returned is checked against the transcript that exists.
    """

    def __init__(self, summarise: Callable[[str], MeetingDigest]) -> None:
        self._summarise = summarise

    def render(self, meta: MeetingMeta, chunks: Sequence[TranscriptChunk]) -> str:
        """Render the note for one finished meeting."""
        return render_note(meta, chunks, self._summarise(transcript_text(chunks)))
