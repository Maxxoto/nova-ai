"""The transcript preprocessor closes a meeting without repeating its overlap.

The live recorder cuts the meeting into 10 s windows with a 2 s overlap, so every
adjacent pair of transcript chunks repeats what was said on the boundary and can
cut a sentence in half. Before the note is summarized the raw transcript stays
untouched as provenance, and this module rebuilds the sentences a person actually
said: duplicate prefix text is dropped, a window-truncated sentence is joined to
the continuation in the next window, and each sentence keeps the original chunk
index and timestamp it came from.

R1 of `docs/prd/contextual-meeting-notes.md`.
"""

from __future__ import annotations

import re
from dataclasses import dataclass
from typing import Sequence

from app.infrastructure.meeting.chunker import TranscriptChunk

#: Smallest token run treated as the shared window overlap.
MIN_OVERLAP_TOKENS = 3
#: How alike the previous suffix and the next prefix must be to count as overlap.
#: One ASR substitution ("ship" vs "give") inside a long overlap still matches.
OVERLAP_SIMILARITY = 0.85

_SENTENCE_END = re.compile(r"[.!?][\"')\]]*$")
_NORMALISE = re.compile(r"[^a-z0-9']+")


@dataclass(frozen=True)
class CitedSentence:
    """One reconstructed sentence and where in the transcript it was said."""

    text: str
    #: Original transcript chunk indexes that contributed tokens to the sentence.
    chunks: tuple[int, ...]
    #: Timestamp where the sentence starts and where its last word ends.
    start: float
    end: float


@dataclass(frozen=True)
class _Token:
    """One word with the chunk it survived from."""

    display: str
    chunk: TranscriptChunk

    @property
    def normalised(self) -> str:
        return _NORMALISE.sub("", self.display.lower())


def _similarity(left: Sequence[str], right: Sequence[str]) -> float:
    """How close two equal-length token runs are, tolerating a few ASR slips.

    Edit distance is measured in tokens, not by subsequence, so a run shifted by
    a token cannot pass as an overlap and eat a unique boundary word.
    """
    if not left or not right:
        return 0.0
    previous = list(range(len(right) + 1))
    for row, a in enumerate(left, start=1):
        current = [row]
        for col, b in enumerate(right, start=1):
            current.append(
                min(
                    previous[col] + 1,
                    current[col - 1] + 1,
                    previous[col - 1] + (0 if a == b else 1),
                )
            )
        previous = current
    edits = previous[-1]
    return 1.0 - edits / max(len(left), len(right))


def _overlap_length(
    stream: Sequence[_Token],
    incoming: Sequence[_Token],
    *,
    min_tokens: int = MIN_OVERLAP_TOKENS,
    threshold: float = OVERLAP_SIMILARITY,
) -> int:
    """Longest suffix of `stream` matching a prefix of `incoming`, or zero."""
    previous = [token.normalised for token in stream]
    nxt = [token.normalised for token in incoming]
    longest = min(len(previous), len(nxt))
    for size in range(longest, min_tokens - 1, -1):
        if _similarity(previous[-size:], nxt[:size]) >= threshold:
            return size
    return 0


def _ends_sentence(token: str) -> bool:
    return bool(_SENTENCE_END.search(token))


def _continues_lowercase(token: str) -> bool:
    """True when `token` reads as a mid-sentence continuation, not a new one."""
    first = next((char for char in token if char.isalpha()), "")
    return bool(first) and first.islower()


def _strip_sentence_end(token: str) -> str:
    """Drop a window-truncation period before appending its continuation."""
    return _SENTENCE_END.sub("", token) or token


def preprocess_transcript(
    chunks: Sequence[TranscriptChunk],
) -> list[CitedSentence]:
    """Rebuild one cited sentence stream from overlapping transcript windows."""
    stream: list[_Token] = []
    for chunk in sorted(chunks, key=lambda item: (item.start, item.index)):
        incoming = [
            _Token(display=token, chunk=chunk)
            for token in chunk.text.split()
            if token.strip()
        ]
        if not incoming:
            continue

        overlap = _overlap_length(stream, incoming) if stream else 0
        remainder = incoming[overlap:]
        if not remainder:
            continue

        # A shared prefix means the next chunk continues the previous window. If
        # the previous window ended on a period only because it was cut there and
        # the continuation starts lowercase, that period is not a real boundary.
        if overlap and stream and _ends_sentence(stream[-1].display):
            if _continues_lowercase(remainder[0].display):
                stream[-1] = _Token(
                    display=_strip_sentence_end(stream[-1].display),
                    chunk=stream[-1].chunk,
                )
        stream.extend(remainder)

    return _sentences(stream)


def _sentences(stream: Sequence[_Token]) -> list[CitedSentence]:
    """Split the reconstructed token stream on sentence punctuation."""
    sentences: list[CitedSentence] = []
    current: list[_Token] = []
    for token in stream:
        current.append(token)
        if _ends_sentence(token.display):
            sentences.append(_sentence(current))
            current = []
    if current:
        sentences.append(_sentence(current))
    return sentences


def _sentence(tokens: Sequence[_Token]) -> CitedSentence:
    unique: list[int] = []
    for token in tokens:
        if token.chunk.index not in unique:
            unique.append(token.chunk.index)
    return CitedSentence(
        text=" ".join(token.display for token in tokens),
        chunks=tuple(unique),
        start=tokens[0].chunk.start,
        end=tokens[-1].chunk.end,
    )
