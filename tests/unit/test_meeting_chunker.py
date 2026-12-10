"""The chunker hands the transcriber overlapping windows it can append while a call runs.

R3 of `docs/prd/meeting-secretary.md`: contiguous, monotonically timestamped
text chunks with a 2 s overlap, silent windows never reaching the model.
"""

import math
from array import array

import pytest

from app.infrastructure.meeting.chunker import (
    OVERLAP_SECONDS,
    SAMPLE_RATE,
    WINDOW_SECONDS,
    MeetingChunker,
    MeetingTranscriber,
)

# A low rate keeps the fixtures small: every rule the chunker applies is
# expressed in seconds, so 1 kHz proves the same thing 16 kHz does.
TEST_RATE = 1_000


def tone(milliseconds: int, amplitude: int = 8_000) -> bytes:
    """Int16-le audio above the silence floor, one sine period per fixture."""
    count = int(TEST_RATE * milliseconds / 1_000)
    samples = array(
        "h",
        (
            int(amplitude * math.sin(2 * math.pi * 220 * i / TEST_RATE))
            for i in range(count)
        ),
    )
    return samples.tobytes()


def silence(milliseconds: int) -> bytes:
    """The same length of digital silence, which must not reach the model."""
    return b"\x00\x00" * int(TEST_RATE * milliseconds / 1_000)


def recording(transcribe) -> tuple[MeetingTranscriber, list[int]]:
    """A transcriber over a 1 kHz chunker, counting the calls it makes."""
    calls: list[int] = []

    def spy(pcm: bytes) -> str:
        calls.append(len(pcm))
        return transcribe(pcm)

    return MeetingTranscriber(spy, MeetingChunker(sample_rate=TEST_RATE)), calls


def test_emits_contiguous_chunks():
    """Each chunk starts where the previous one ends minus the 2 s overlap."""
    transcriber, _ = recording(lambda pcm: f"window of {len(pcm)} bytes")

    chunks = []
    for _ in range(3):
        chunks.extend(transcriber.push(tone(10_000)))
    chunks.extend(transcriber.flush())

    assert len(chunks) == 4, "30 s of audio at a 10 s window is 4 overlapping windows"
    assert [chunk.index for chunk in chunks] == [0, 1, 2, 3]
    assert all(chunk.text for chunk in chunks)

    assert chunks[0].start == 0.0
    assert chunks[0].end == pytest.approx(WINDOW_SECONDS)
    for previous, current in zip(chunks, chunks[1:]):
        assert current.start > previous.start, "timestamps must only move forward"
        assert current.start == pytest.approx(previous.end - OVERLAP_SECONDS)
    for chunk in chunks[:-1]:
        assert chunk.end == pytest.approx(chunk.start + WINDOW_SECONDS)
    assert chunks[-1].end == pytest.approx(30.0), "the tail ends where the call did"


def test_overlap_is_the_same_audio_on_both_chunks():
    """The 2 s overlap is the previous window's tail, not a fresh 2 s of audio."""
    chunker = MeetingChunker(sample_rate=TEST_RATE)

    windows = chunker.push(tone(20_000))
    windows.extend(chunker.flush())

    overlap_samples = int(OVERLAP_SECONDS * TEST_RATE)
    overlap_bytes = overlap_samples * 2
    for previous, current in zip(windows, windows[1:]):
        assert previous.pcm[-overlap_bytes:] == current.pcm[:overlap_bytes]
        assert current.start * TEST_RATE == previous.end * TEST_RATE - overlap_samples


def test_silent_windows_never_reach_the_transcriber():
    """Silence is skipped before the model, and the clock keeps running."""
    transcriber, calls = recording(lambda pcm: "spoken")

    assert transcriber.push(tone(10_000)) != [], "the loud window is transcribed"
    transcriber.flush()
    loud_calls = len(calls)
    assert loud_calls >= 1

    assert transcriber.push(silence(30_000)) == [], "30 s of silence is no chunk"
    assert len(calls) == loud_calls, "the model is never asked about silence"

    after_gap = transcriber.push(tone(10_000))
    assert after_gap != []
    assert after_gap[0].start >= 30.0, "a skipped window does not rewind the clock"


def test_a_window_the_model_hears_nothing_in_is_not_a_chunk():
    """A window with room tone the model returns nothing for is dropped too."""
    transcriber, calls = recording(lambda pcm: "   ")

    assert transcriber.push(tone(20_000)) == []
    assert len(calls) == 2, "the model is still asked; the empty answer is dropped"


def test_flush_keeps_the_tail_of_a_meeting():
    """A call that stops mid-window still yields the audio it already heard."""
    transcriber, _ = recording(lambda pcm: "partial")

    chunks = transcriber.push(tone(12_000))
    chunks.extend(transcriber.flush())

    assert [chunk.start for chunk in chunks] == [0.0, pytest.approx(8.0)]
    assert chunks[-1].end == pytest.approx(12.0)
    assert chunks[-1].text == "partial"


def test_window_and_overlap_defaults_are_the_product_ones():
    """16 kHz, 10 s window, 2 s overlap: the timeline R2 mixes at."""
    chunker = MeetingChunker()

    assert chunker.sample_rate == SAMPLE_RATE == 16_000
    assert WINDOW_SECONDS == 10.0
    assert OVERLAP_SECONDS == 2.0
    assert (chunker.window_samples, chunker.step_samples) == (160_000, 128_000)


def test_an_overlap_as_long_as_the_window_is_refused():
    """Overlap >= window would emit the same audio forever."""
    with pytest.raises(ValueError):
        MeetingChunker(window_seconds=2.0, overlap_seconds=2.0)
