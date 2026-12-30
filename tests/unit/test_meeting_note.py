"""A note is what a person reads: front matter, three sections, and citations.

R6 of `docs/prd/meeting-secretary.md`: a meeting that ended with a vault configured
renders as one markdown document whose front matter says when it was, how long it ran
and which rule matched, and whose Summary, Decisions and Action items each point back
at the transcript line they were read from.

R7: where that document lands. A vault keeps one note per day, so a meeting appends to
the day it happened in instead of starting a file of its own, and the append is a
rename of a finished temp file — the day's note is never truncated and never written
outside the vault it was configured with.
"""

import os
from dataclasses import replace
from datetime import datetime, timedelta, timezone
from pathlib import Path

import pytest

from app.infrastructure.meeting import writer as note_writer
from app.infrastructure.meeting.chunker import TranscriptChunk
from app.infrastructure.meeting.note import (
    CitedLine,
    MeetingDigest,
    MeetingMeta,
    MeetingNoteWriter,
    render_note,
)
from app.infrastructure.meeting.writer import VaultNoteWriter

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


def test_summary_input_carries_source_labels():
    """R2: the summary input keeps which side of the call each line came from."""
    seen: list[str] = []

    def summarise(prompt: str) -> MeetingDigest:
        seen.append(prompt)
        return digest()

    labelled = [
        replace(chunk, source=source)
        for chunk, source in zip(transcript(), ("microphone", "call", "microphone"))
    ]
    MeetingNoteWriter(summarise).render(meta(), labelled)

    assert len(seen) == 1
    prompt = seen[0]
    assert "[chunk 0 · 00:00] [source: microphone] We ship the vault row" in prompt
    assert "[chunk 1 · 00:08] [source: call] The transcript stays" in prompt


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


def test_the_note_records_its_language():
    """Front matter says which language was heard, and a mixed note says so."""
    heard = [
        replace(chunk, language=language)
        for chunk, language in zip(transcript(), ("en", "en", "en"))
    ]
    document = render_note(meta(), heard, digest())
    assert "language: en" in front_matter(document)
    assert "mixed languages" not in document, "one language is not a mixed note"

    mixed = [
        replace(chunk, language=language)
        for chunk, language in zip(transcript(), ("id", "en", "id"))
    ]
    document = render_note(meta(), mixed, digest())
    assert "language: mixed (en, id)" in front_matter(document)
    body = document.split("---\n", 2)[2].lstrip("\n")
    assert body.startswith("> This meeting mixed languages"), (
        "the mark sits above the sections, where it is read first"
    )
    assert "en" in body.splitlines()[0] and "id" in body.splitlines()[0]

    nobody_said = render_note(meta(), transcript(), digest())
    assert "language: unknown" in front_matter(nobody_said), (
        "a transcript with no language reported is recorded as unknown, not guessed"
    )


def test_a_meeting_past_an_hour_reads_in_hours():
    """The duration is the one a person says out loud, at both sizes."""
    long_meeting = replace(meta(), duration_seconds=3725.0)

    assert "duration: 1h 02m 05s" in front_matter(
        render_note(long_meeting, transcript(), digest())
    )


def vault(tmp_path: Path) -> Path:
    """The Obsidian vault the user picked in Settings."""
    root = tmp_path / "Brain"
    root.mkdir()
    return root


def test_appends_to_existing_daily_note(tmp_path: Path):
    """The day's note keeps what was in it, and gains the meeting under a heading."""
    root = vault(tmp_path)
    daily = root / "2026-12-10.md"
    kept = "# Thursday\n\n- woke at 06:00\n- shipped the mixer\n"
    daily.write_text(kept, encoding="utf-8")
    document = render_note(meta(), transcript(), digest())

    written = VaultNoteWriter(root).write(meta(), "Meet with Andi", document)

    assert written == daily, "the note lands in the day it happened in"
    text = daily.read_text(encoding="utf-8")
    assert text.startswith(kept), "the day's own note survives verbatim"
    assert text.count("## Meet with Andi") == 1
    assert text.index("## Meet with Andi") > len(kept), "appended, not interleaved"

    appended = text[text.index("## Meet with Andi") :]
    assert appended.startswith("## Meet with Andi\n")
    for heading in ("## Summary", "## Decisions", "## Action items"):
        assert heading in appended, "the appended meeting keeps its sections"
    assert "- Write the note by Friday. [chunk 2 · 00:16]" in appended
    assert "meeting: 01JE4V8W5Q0X9XQ3YQ2P8QW3ZK" not in appended, (
        "a second front matter block is not a daily note"
    )

    # A second meeting the same day appends after the first, still never truncating.
    VaultNoteWriter(root).write(
        replace(meta(), started=meta().started + timedelta(hours=1)),
        "Standup",
        document,
    )
    second = daily.read_text(encoding="utf-8")
    assert second.startswith(text), "the first meeting is still there, in order"
    assert second.index("## Meet with Andi") < second.index("## Standup")


def test_the_first_meeting_of_the_day_creates_the_note(tmp_path: Path):
    """No note for the day yet: one is created, with the meeting's front matter."""
    root = vault(tmp_path)

    written = VaultNoteWriter(root).write(
        meta(), "Meet with Andi", render_note(meta(), transcript(), digest())
    )

    assert written == root / "2026-12-10.md"
    text = written.read_text(encoding="utf-8")
    assert front_matter(text).splitlines()[0] == "date: 2026-12-10"
    assert text.index("## Meet with Andi") < text.index("## Summary")
    assert list(sections(text)) == [
        "Meet with Andi",
        "Summary",
        "Decisions",
        "Action items",
    ]


def test_the_daily_note_is_replaced_from_a_temp_file_in_the_vault(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
):
    """The append is a rename of a finished file, not a write into the day's note."""
    root = vault(tmp_path)
    daily = root / "2026-12-10.md"
    daily.write_text("# Thursday\n", encoding="utf-8")
    renames: list[tuple[Path, Path]] = []
    replace_file = os.replace

    def spy(source, destination):
        renames.append((Path(source), Path(destination)))
        replace_file(source, destination)

    monkeypatch.setattr(note_writer.os, "replace", spy)

    VaultNoteWriter(root).write(
        meta(), "Meet with Andi", render_note(meta(), transcript(), digest())
    )

    assert len(renames) == 1, "one note, one rename"
    source, destination = renames[0]
    assert destination == daily
    assert source.parent == root, "same directory, so the rename is atomic"
    assert source.name.startswith(".2026-12-10.md")
    assert not source.exists(), "the temp file does not outlive the rename"
    assert daily.read_text(encoding="utf-8").startswith("# Thursday\n")


def test_refuses_a_write_outside_the_vault(tmp_path: Path):
    """A symlinked day cannot carry the meeting's audio-borne notes out of the vault."""
    root = vault(tmp_path)
    outside = tmp_path / "elsewhere.md"
    outside.write_text("# Not the vault\n", encoding="utf-8")
    (root / "2026-12-10.md").symlink_to(outside)

    with pytest.raises(ValueError, match="outside the vault"):
        VaultNoteWriter(root).write(
            meta(), "Meet with Andi", render_note(meta(), transcript(), digest())
        )

    assert outside.read_text(encoding="utf-8") == "# Not the vault\n"


def test_a_missing_vault_is_refused_not_created(tmp_path: Path):
    """A vault that is not there is the user's path to fix, not a tree to invent."""
    missing = tmp_path / "Nowhere"

    with pytest.raises(ValueError, match="vault"):
        VaultNoteWriter(missing).write(
            meta(), "Meet with Andi", render_note(meta(), transcript(), digest())
        )

    assert not missing.exists()
