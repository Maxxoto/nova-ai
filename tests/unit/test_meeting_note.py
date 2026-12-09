"""A note is what a person reads: front matter, three sections, and citations.

R6 of `docs/prd/meeting-secretary.md`: a meeting that ended with a vault configured
renders as one markdown document whose front matter says when it was, how long it ran
and which rule matched, and whose Summary, Decisions and Action items each point back
at the transcript line they were read from.
"""

from dataclasses import replace
from datetime import datetime, timedelta, timezone

import pytest

from app.infrastructure.meeting.chunker import TranscriptChunk
from app.infrastructure.meeting.note import (
    CitedLine,
    MeetingDigest,
    MeetingMeta,
    MeetingNoteWriter,
    render_note,
)

JAKARTA = timezone(timedelta(hours=7))


def meta() -> MeetingMeta:
    """The meeting the fixtures describe: a 42m 12s Google Meet, 21:04 WIB."""
    return MeetingMeta(
        meeting_id="01JE4V8W5Q0X9XQ3YQ2P8QW3ZK",
        rule="Google Meet",
        started=datetime(2026, 12, 10, 21, 4, 0, tzinfo=JAKARTA),
        duration_seconds=2532.0,
    )


def transcript() -> list[TranscriptChunk]:
    return [
        TranscriptChunk(
            index=0, start=0.0, end=10.0, text="We ship the vault row this week."
        ),
        TranscriptChunk(
            index=1, start=8.0, end=18.0, text="The transcript stays on this Mac."
        ),
        TranscriptChunk(
            index=2, start=16.0, end=26.0, text="Ruo writes the note by Friday."
        ),
    ]


def digest() -> MeetingDigest:
    """What a model that read the transcript would answer, one citation per line."""
    return MeetingDigest(
        summary=(CitedLine("Both sides agreed to ship the vault row this week.", 0),),
        decisions=(CitedLine("Meeting audio and transcript never leave this Mac.", 1),),
        action_items=(CitedLine("Write the note by Friday.", 2),),
    )


def front_matter(document: str) -> str:
    """The YAML block the note opens with, delimiters stripped."""
    assert document.startswith("---\n"), "a note opens with front matter"
    return document.split("---\n", 2)[1]


def sections(document: str) -> dict[str, str]:
    """The note's `## ` sections, by heading, with their body."""
    body = document.split("---\n", 2)[2]
    found: dict[str, str] = {}
    for block in body.split("## ")[1:]:
        title, _, text = block.partition("\n")
        found[title.strip()] = text.strip()
    return found


def test_renders_front_matter_and_citations():
    """Front matter names the meeting; every section cites the line it came from."""
    document = render_note(meta(), transcript(), digest())

    header = front_matter(document)
    assert "date: 2026-12-10" in header
    assert "duration: 42m 12s" in header
    assert "rule: Google Meet" in header
    assert "meeting: 01JE4V8W5Q0X9XQ3YQ2P8QW3ZK" in header

    body = sections(document)
    assert list(body) == ["Summary", "Decisions", "Action items"]

    assert body["Summary"] == (
        "- Both sides agreed to ship the vault row this week. [chunk 0 · 00:00]"
    )
    assert body["Decisions"] == (
        "- Meeting audio and transcript never leave this Mac. [chunk 1 · 00:08]"
    )
    assert body["Action items"] == "- Write the note by Friday. [chunk 2 · 00:16]"


def test_the_summariser_is_given_the_whole_transcript_in_order():
    """The model reads every line once, timestamped, in the order it was said."""
    seen: list[str] = []

    def summarise(prompt: str) -> MeetingDigest:
        seen.append(prompt)
        return digest()

    MeetingNoteWriter(summarise).render(meta(), transcript())

    assert len(seen) == 1, "one call reads the meeting"
    prompt = seen[0]
    assert "[chunk 2 · 00:16] Ruo writes the note by Friday." in prompt
    assert prompt.index("We ship the vault row") < prompt.index("The transcript stays")
    assert prompt.index("The transcript stays") < prompt.index("Ruo writes the note")


def test_a_citation_the_transcript_cannot_back_is_refused():
    """A line nobody said is a bug in the note, not something to write down."""
    unbacked = MeetingDigest(
        summary=(),
        decisions=(CitedLine("Something nobody said.", 9),),
        action_items=(),
    )

    with pytest.raises(ValueError, match="9"):
        render_note(meta(), transcript(), unbacked)


def test_a_section_with_nothing_noted_says_so():
    """An empty section is stated, never a heading with nothing under it."""
    document = render_note(meta(), transcript(), MeetingDigest())

    assert set(sections(document).values()) == {"_None noted._"}


def test_a_meeting_past_an_hour_reads_in_hours():
    """The duration is the one a person says out loud, at both sizes."""
    long_meeting = replace(meta(), duration_seconds=3725.0)

    assert "duration: 1h 02m 05s" in front_matter(
        render_note(long_meeting, transcript(), digest())
    )
