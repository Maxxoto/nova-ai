"""R3: a meeting summary uses the meeting's context and names owners/deadlines.

The transcript alone does not say what the call was (title, rule, date, duration,
language, source labels, keyterms). R3 of `docs/prd/contextual-meeting-notes.md`
requires the brain to carry that context into summarization and return Summary,
Decisions and Action items, naming the owner and deadline the transcript states.
"""

import asyncio
import json
from datetime import datetime, timedelta, timezone
from pathlib import Path

from app.infrastructure.meeting.chunker import TranscriptChunk
from app.infrastructure.meeting.note import MeetingDigest, render_note, MeetingMeta
from app.infrastructure.meeting.summary import MeetingContext, summarize_meeting

FIXTURE = Path(__file__).resolve().parents[1] / "fixtures" / "meeting-context"
JAKARTA = timezone(timedelta(hours=7))


def fixture_chunks() -> list[TranscriptChunk]:
    lines = (FIXTURE / "transcript.jsonl").read_text(encoding="utf-8").splitlines()
    chunks = [TranscriptChunk(**json.loads(line)) for line in lines if line.strip()]
    # The shell records which side of the call each window came from (R2).
    sides = ("microphone", "call", "microphone", "call", "microphone", "call", "microphone", "call")
    return [
        TranscriptChunk(
            index=chunk.index,
            start=chunk.start,
            end=chunk.end,
            text=chunk.text,
            language="en",
            source=side,
        )
        for chunk, side in zip(chunks, sides)
    ]


def context() -> MeetingContext:
    return MeetingContext(
        title="Project Atlas weekly sync",
        rule="manual",
        started=datetime(2026, 12, 23, 10, 0, tzinfo=JAKARTA),
        duration_seconds=83.9445625,
        language="en",
        sources=("microphone", "call"),
        keyterms=("Project Atlas", "Google Workspace", "email verification"),
    )


def test_summarizes_decisions_actions_with_context():
    """The prompt carries every context field and the digest keeps owners/deadlines."""
    chunks = fixture_chunks()
    prompts: list[str] = []

    async def complete(prompt: str) -> str:
        prompts.append(prompt)
        return json.dumps(
            {
                "summary": [
                    {
                        "text": "The team keeps the beta on Friday and prioritizes email verification.",
                        "chunks": [5],
                    }
                ],
                "decisions": [
                    {
                        "text": "The beta stays on Friday and only pilot customers are invited until verification is fixed.",
                        "chunks": [5],
                    }
                ],
                "action_items": [
                    {
                        "text": "Fix Google Workspace verification by Thursday afternoon.",
                        "owner": "Fred",
                        "deadline": "Thursday afternoon",
                        "chunks": [4],
                    },
                    {
                        "text": "Update release notes and send the pilot invitation by Wednesday noon.",
                        "owner": "Priya",
                        "deadline": "Wednesday noon",
                        "chunks": [6],
                    },
                ],
            }
        )

    digest = asyncio.run(summarize_meeting(context(), chunks, complete))

    assert len(prompts) == 1, "one model call summarizes the meeting"
    prompt = prompts[0]
    for expected in (
        "Project Atlas weekly sync",
        "manual",
        "2026-12-23",
        "1m 24s",
        "en",
        "microphone",
        "call",
        "Google Workspace",
        "email verification",
        "[chunk 5 · 00:40]",
    ):
        assert expected in prompt, f"meeting context missing from prompt: {expected}"
    assert "owner" in prompt.lower() and "deadline" in prompt.lower()

    assert isinstance(digest, MeetingDigest)
    assert digest.summary
    assert digest.decisions
    assert [item.owner for item in digest.action_items] == ["Fred", "Priya"]
    assert [item.deadline for item in digest.action_items] == [
        "Thursday afternoon",
        "Wednesday noon",
    ]
    assert digest.action_items[0].chunk == 4

    rendered = render_note(
        MeetingMeta(
            meeting_id="01MAHJ8XN2915AG8ERWTPD23WM",
            rule="manual",
            started=datetime(2026, 12, 23, 10, 0, tzinfo=JAKARTA),
            duration_seconds=83.9445625,
        ),
        chunks,
        digest,
    )
    assert "## Summary" in rendered
    assert "## Decisions" in rendered
    assert "## Action items" in rendered
    assert "owner: Fred" in rendered
    assert "deadline: Thursday afternoon" in rendered


def test_rejects_unknown_citations():
    """R4: invented citations are dropped; fallback keeps every citation real."""
    chunks = fixture_chunks()
    known = {chunk.index for chunk in chunks}

    mixed = json.dumps(
        {
            "summary": [
                {"text": "The team keeps the beta on Friday.", "chunks": [5]},
                {"text": "They signed a contract with Mars.", "chunks": [99]},
            ],
            "decisions": [
                {"text": "The beta stays on Friday.", "chunks": [5, 42]},
            ],
            "action_items": [
                {
                    "text": "Fix Google Workspace verification.",
                    "owner": "Fred",
                    "chunks": [4],
                },
                {"text": "Rewrite the pricing page tonight.", "chunks": [100]},
            ],
        }
    )
    digest = asyncio.run(
        summarize_meeting(context(), chunks, lambda prompt: mixed)
    )

    lines = [*digest.summary, *digest.decisions, *digest.action_items]
    assert [line.text for line in lines] == [
        "The team keeps the beta on Friday.",
        "Fix Google Workspace verification.",
    ], "only lines whose every chunk exists survive"
    assert all(set(line.cited_chunks()) <= known for line in lines)

    invented = json.dumps(
        {
            "summary": [{"text": "Invented summary.", "chunks": [99]}],
            "decisions": [{"text": "Invented decision.", "chunks": [100]}],
            "action_items": [{"text": "Invented action.", "chunks": [101]}],
        }
    )
    first = asyncio.run(
        summarize_meeting(context(), chunks, lambda prompt: invented)
    )
    second = asyncio.run(
        summarize_meeting(context(), chunks, lambda prompt: invented)
    )
    assert first == second, "the extractive fallback is deterministic"
    fallback_lines = [*first.summary, *first.decisions, *first.action_items]
    assert fallback_lines, "fallback still yields grounded lines"
    assert all(set(line.cited_chunks()) <= known for line in fallback_lines)

    rendered = render_note(
        MeetingMeta(
            meeting_id="01MAHJ8XN2915AG8ERWTPD23WM",
            rule="manual",
            started=datetime(2026, 12, 23, 10, 0, tzinfo=JAKARTA),
            duration_seconds=83.9445625,
        ),
        chunks,
        first,
    )
    assert "Invented" not in rendered
    for heading in ("## Summary", "## Decisions", "## Action items"):
        assert heading in rendered
