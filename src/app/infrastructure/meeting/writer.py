"""Put a finished meeting's note where the user will find it again.

A vault is a daily log, not a directory of strangers: Obsidian's own convention is
one note per day, the note a person already opens in the evening. A meeting that
wrote `meetings/2026-12-10-meet-with-andi.md` would be one more file nobody looks
at, so `VaultNoteWriter` appends the meeting into that day's note instead, under a
`## <meeting title>` heading, leaving what the user wrote that day exactly as it
was.

Two rules make that safe enough to run unattended, because the note is written
while the call just ended and nothing is watching:

- **The day's note is never truncated.** The new text is assembled in full, written
  to a temp file in the same directory, and renamed over the target — the rename is
  atomic, so a crash leaves either the old note or the new one, never half of one.
- **Nothing is written outside the vault.** The day's note is resolved before it is
  touched, and a path that resolves out of the configured vault (a symlink into
  `~/Documents`, say) is refused rather than followed.

Rendering the document is `note.render_note`; this module only decides where it
lands. R7 of `docs/prd/meeting-secretary.md`.
"""

from __future__ import annotations

import os
import stat
import tempfile
from pathlib import Path

from app.infrastructure.meeting.note import MeetingMeta

#: One note per day, the file name Obsidian's daily notes default to.
DAILY_NOTE_FORMAT = "{date}.md"
#: The mode a new daily note gets; an existing note keeps the one it had.
NEW_NOTE_MODE = 0o644
#: Where the rendered document's front matter starts and ends.
FRONT_MATTER_FENCE = "\n---\n"


def _split_front_matter(document: str) -> tuple[str, str]:
    """The document's YAML block and the body it introduces.

    A daily note has one front matter block at most, and it is the note's own, so
    an appended meeting contributes its body only. A document with no front matter
    is all body.
    """
    if not document.startswith("---\n"):
        return "", document.lstrip("\n")
    end = document.find(FRONT_MATTER_FENCE, len("---\n"))
    if end == -1:
        return "", document
    fence_end = end + len(FRONT_MATTER_FENCE)
    return document[:fence_end], document[fence_end:].lstrip("\n")


class VaultNoteWriter:
    """Append one meeting's rendered note into its day, inside the vault."""

    def __init__(self, vault: Path | str) -> None:
        self._vault = Path(vault)

    def write(self, meta: MeetingMeta, title: str, document: str) -> Path:
        """Append `document` to the day's note under `## <title>`; return the file."""
        heading = title.strip()
        if not heading:
            raise ValueError("a meeting needs a title to be appended under")
        target = self._daily_note(meta.started.date().isoformat())

        front_matter, body = _split_front_matter(document)
        section = f"## {heading}\n\n{body.rstrip(chr(10))}\n"

        current = target.read_text(encoding="utf-8") if target.exists() else ""
        if current.strip():
            # The day's note already exists: append, and keep its own front matter.
            text = current.rstrip("\n") + "\n\n" + section
        else:
            text = front_matter + section

        self._replace(target, text)
        return target

    def _daily_note(self, day: str) -> Path:
        """The day's note, refused when the vault or the path is not what it seems."""
        root = self._vault
        if not root.is_dir():
            raise ValueError(f"the vault {root} is not a directory that exists")
        target = root / DAILY_NOTE_FORMAT.format(date=day)
        if not target.resolve().is_relative_to(root.resolve()):
            raise ValueError(
                f"{target} resolves outside the vault {root}; refusing to write there"
            )
        return target

    def _replace(self, target: Path, text: str) -> None:
        """Write `text` to `target` through a temp file in the same directory."""
        mode = (
            stat.S_IMODE(target.stat().st_mode) if target.exists() else NEW_NOTE_MODE
        )
        handle, temp = tempfile.mkstemp(
            prefix=f".{target.name}", suffix=".tmp", dir=target.parent
        )
        temp_path = Path(temp)
        try:
            with os.fdopen(handle, "w", encoding="utf-8", newline="\n") as stream:
                stream.write(text)
                stream.flush()
                os.fsync(stream.fileno())
            os.chmod(temp_path, mode)
            os.replace(temp_path, target)
        except BaseException:
            temp_path.unlink(missing_ok=True)
            raise
