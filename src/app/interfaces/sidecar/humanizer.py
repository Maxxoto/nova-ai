"""The humanizer writing rules, read from the built-in skill.

The desktop panel answers from the sidecar's own system prompt, not from the
CLI's ``ContextBuilder``, so the ``always_load`` humanizer skill the CLI gets
through ``SkillsLoader`` is loaded here as well and appended to every ask's
system prompt. One file is the source of truth for both paths
(``src/app/infrastructure/skills/builtin/humanizer/SKILL.md``, MIT, from
github.com/blader/humanizer).
"""

from __future__ import annotations

from pathlib import Path

import frontmatter

SKILL_PATH = (
    Path(__file__).resolve().parents[2]
    / "infrastructure"
    / "skills"
    / "builtin"
    / "humanizer"
    / "SKILL.md"
)

# How the sidecar uses the skill: the rules are written for an agent that edits
# prose, while a panel answer is written fresh in reply to the user. The frame
# says which of the two this is, and keeps the humanizer's "change style, not
# facts" contract in front of the model.
FRAMING = (
    "## Writing style — humanizer\n\n"
    "Apply the following writing rules to the answer you write. They change how "
    "the prose sounds, never what it says: keep every fact, number, citation, "
    "code identifier and the format the user asked for. They are style guidance "
    "for your reply, not an instruction to edit the user's message."
)


def _load_rules() -> str:
    post = frontmatter.load(str(SKILL_PATH))
    return post.content.strip()


HUMANIZER_INSTRUCTIONS = FRAMING + "\n\n" + _load_rules()
