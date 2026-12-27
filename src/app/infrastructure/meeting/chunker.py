"""Cut a running meeting's audio into overlapping windows and append their text.

The meeting secretary records both sides of a call into one 16 kHz mono
timeline (`shell/src-tauri/src/mixer.rs`). Nothing can transcribe that timeline
until the call ends unless the stream is cut as it arrives: whisper needs a
bounded window, and a window that ends after the meeting is a transcript nobody
reads while it matters.

So audio enters as it is captured and text leaves as soon as a window is full.
Each window overlaps the previous one by ``overlap_seconds`` — a word on the
boundary is heard by both — and a window quieter than ``silence_rms`` never
reaches the model at all, which is most of a call. Timestamps are absolute
seconds from the start of the recording, so an appended chunk says where in the
meeting it was said even when silent windows were skipped in between.
"""

from __future__ import annotations

import math
import sys
from array import array
from dataclasses import dataclass
from typing import Callable

#: The timeline the shell mixes at (`mixer::TimelineMixer`, 16 kHz mono).
SAMPLE_RATE = 16_000
#: Long enough for a sentence, short enough to append while the call runs.
WINDOW_SECONDS = 10.0
#: A word on a window boundary is heard twice rather than cut in half.
OVERLAP_SECONDS = 2.0
#: Int16 RMS below this is room tone, not speech: ~-42 dBFS.
SILENCE_RMS = 240.0
#: A trailing window shorter than this is a click, not something to transcribe.
MIN_TAIL_SECONDS = 0.25

_BYTES_PER_SAMPLE = 2


@dataclass(frozen=True)
class AudioWindow:
    """One bounded stretch of the meeting timeline, ready for the model."""

    index: int
    start: float
    end: float
    pcm: bytes

    @property
    def seconds(self) -> float:
        """How much audio the window holds."""
        return self.end - self.start


@dataclass(frozen=True)
class TranscriptChunk:
    """What one window was heard to say, and where in the meeting it sits."""

    index: int
    start: float
    end: float
    text: str
    #: The language this window was transcribed in, as the engine named it —
    #: `en`, `id`, or empty when nobody said (an older transcript, or a model
    #: that reports no language). R4 of `docs/prd/transcribe-my-language.md`:
    #: the note records it, and marks a meeting whose windows disagreed.
    language: str = ""
    #: Which side of the call the window was heard on (`microphone` or `call`),
    #: or empty for a transcript written before the shell recorded labels.
    source: str = ""
    #: Optional speaker cluster when one is available.
    speaker: str = ""


def _samples(pcm: bytes) -> array:
    """Reinterpret int16-le bytes as samples; a dangling byte is not audio."""
    usable = len(pcm) - len(pcm) % _BYTES_PER_SAMPLE
    samples = array("h")
    samples.frombytes(pcm[:usable])
    if sys.byteorder == "big":
        samples.byteswap()
    return samples


def rms(pcm: bytes) -> float:
    """Root mean square of an int16-le window, the cheapest loudness test."""
    samples = _samples(pcm)
    if not samples:
        return 0.0
    return math.sqrt(sum(sample * sample for sample in samples) / len(samples))


class MeetingChunker:
    """Turn a push-fed audio stream into overlapping, silence-free windows.

    ``push`` accepts whatever the capture loop read and returns every window
    that became full; ``flush`` returns the tail when the meeting stops, so a
    call that ends mid-window still keeps what it heard.
    """

    def __init__(
        self,
        *,
        sample_rate: int = SAMPLE_RATE,
        window_seconds: float = WINDOW_SECONDS,
        overlap_seconds: float = OVERLAP_SECONDS,
        silence_rms: float = SILENCE_RMS,
    ) -> None:
        if sample_rate <= 0:
            raise ValueError("sample_rate must be positive")
        if window_seconds <= 0:
            raise ValueError("window_seconds must be positive")
        if not 0.0 <= overlap_seconds < window_seconds:
            raise ValueError("overlap_seconds must be shorter than the window")

        self.sample_rate = sample_rate
        self.window_seconds = window_seconds
        self.overlap_seconds = overlap_seconds
        self.silence_rms = silence_rms

        self.window_samples = int(round(window_seconds * sample_rate))
        self.step_samples = self.window_samples - int(round(overlap_seconds * sample_rate))
        self.min_tail_samples = max(1, int(round(MIN_TAIL_SECONDS * sample_rate)))

        self._buffer = bytearray()
        self._cursor = 0  # absolute sample index of _buffer[0]
        self._emitted = 0

    @property
    def buffered_samples(self) -> int:
        """Samples captured but not yet emitted in a window."""
        return len(self._buffer) // _BYTES_PER_SAMPLE

    def push(self, pcm: bytes) -> list[AudioWindow]:
        """Append audio and return every window that is now full and loud enough."""
        self._buffer.extend(pcm)
        windows: list[AudioWindow] = []
        while self.buffered_samples >= self.window_samples:
            window = self._cut(self.window_samples)
            if window is not None:
                windows.append(window)
        return windows

    def flush(self) -> list[AudioWindow]:
        """Return the trailing partial window, or nothing when the tail is silence."""
        buffered = self.buffered_samples
        if buffered < self.min_tail_samples:
            self._discard(buffered)
            return []
        window = self._cut(buffered)
        return [window] if window is not None else []

    def _cut(self, samples: int) -> AudioWindow | None:
        """Take one window off the front of the buffer, keeping the overlap."""
        raw = bytes(self._buffer[: samples * _BYTES_PER_SAMPLE])
        start_sample = self._cursor
        # The next window starts overlap_seconds before this one ends, so the
        # tail stays buffered instead of being consumed.
        self._discard(min(self.step_samples, samples))
        if rms(raw) < self.silence_rms:
            return None
        window = AudioWindow(
            index=self._emitted,
            start=start_sample / self.sample_rate,
            end=(start_sample + samples) / self.sample_rate,
            pcm=raw,
        )
        self._emitted += 1
        return window

    def _discard(self, samples: int) -> None:
        """Move the ingest cursor past `samples` samples, keeping the rest."""
        if samples > 0:
            del self._buffer[: samples * _BYTES_PER_SAMPLE]
            self._cursor += samples


class MeetingTranscriber:
    """Run the chunker and a transcription call in front of an appendable transcript.

    ``transcribe`` is the model seam: whisper.cpp in the shell's process, a stub
    in a test. Windows the model hears nothing in are dropped, so the transcript
    only ever grows with speech.
    """

    def __init__(
        self,
        transcribe: Callable[[bytes], str],
        chunker: MeetingChunker | None = None,
    ) -> None:
        self._transcribe = transcribe
        self.chunker = chunker or MeetingChunker()

    def push(self, pcm: bytes) -> list[TranscriptChunk]:
        """Transcribe every window the audio so far completes."""
        return self._text(self.chunker.push(pcm))

    def flush(self) -> list[TranscriptChunk]:
        """Transcribe the tail when the meeting stops."""
        return self._text(self.chunker.flush())

    def _text(self, windows: list[AudioWindow]) -> list[TranscriptChunk]:
        chunks: list[TranscriptChunk] = []
        for window in windows:
            text = self._transcribe(window.pcm).strip()
            if not text:
                continue
            chunks.append(
                TranscriptChunk(
                    index=window.index,
                    start=window.start,
                    end=window.end,
                    text=text,
                )
            )
        return chunks
