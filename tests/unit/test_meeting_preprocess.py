"""R1: a closed meeting's overlapping transcript becomes cited sentences.

The committed 1-minute Project Atlas fixture repeats every 2 s window boundary and
cuts sentences mid-clause. R1 of `docs/prd/contextual-meeting-notes.md` requires
the preprocessor to collapse those duplicates, repair the sentence boundaries and
keep each surviving sentence's original chunk index and timestamp.
"""

import json
from pathlib import Path

from app.infrastructure.meeting.chunker import TranscriptChunk
from app.infrastructure.meeting.preprocess import preprocess_transcript

FIXTURE = Path(__file__).resolve().parents[1] / "fixtures" / "meeting-context"


def fixture_chunks() -> list[TranscriptChunk]:
    lines = (FIXTURE / "transcript.jsonl").read_text(encoding="utf-8").splitlines()
    return [TranscriptChunk(**json.loads(line)) for line in lines if line.strip()]


def test_overlap_dedupe_keeps_citations():
    """Duplicates collapse, boundaries repair, and every sentence keeps its chunk."""
    chunks = fixture_chunks()
    sentences = preprocess_transcript(chunks)
    full = " ".join(sentence.text for sentence in sentences)

    assert len(sentences) >= 18
    assert full.lower().count("beta feedback from the pilot customers") == 1
    assert "And the beta feedback from the pilot customers" not in full
    # Window-truncated clauses are joined to their continuation in the next window.
    assert "ship the beta without that fix and catch it next week." in full
    assert "make email verification the top priority." in full
    assert "I will also check the Atlas metrics dashboard latency." in full
    assert "moves to the nightly job next sprint." in full
    assert full.count("check the Atlas metrics dashboard latency") == 1

    by_index = {chunk.index: chunk for chunk in chunks}
    for sentence in sentences:
        assert sentence.text.strip()
        assert sentence.text.endswith((".", "?", "!"))
        assert sentence.chunks, "a sentence must cite at least one source chunk"
        assert all(index in by_index for index in sentence.chunks)
        assert sentence.start == by_index[sentence.chunks[0]].start
        assert sentence.end == by_index[sentence.chunks[-1]].end

    joined = next(s for s in sentences if "without that fix" in s.text)
    assert joined.chunks == (2, 3)
    assert joined.start == 16.0

    first = sentences[0]
    assert first.text == "Good morning, everyone."
    assert first.chunks == (1,)
    assert first.start == 8.0
