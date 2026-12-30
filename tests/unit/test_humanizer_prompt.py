"""The humanizer skill (github.com/blader/humanizer) reaches both system prompts.

The built-in skill is ``always_load``, so the CLI's ``ContextBuilder`` puts it
in its system prompt; the desktop panel answers from the sidecar's own prompt
builder, which reads the same file through ``interfaces.sidecar.humanizer``.
"""

from __future__ import annotations

import asyncio
from pathlib import Path

from app.infrastructure.skills import ContextBuilder, SkillsLoader
from app.interfaces.sidecar.humanizer import HUMANIZER_INSTRUCTIONS, SKILL_PATH


def test_builtin_humanizer_skill_is_always_loaded_into_the_cli_prompt(tmp_path: Path) -> None:
    assert SKILL_PATH.is_file(), "the built-in humanizer skill is missing"
    loader = SkillsLoader(tmp_path)
    skills = {skill.name: skill for skill in loader.load_all(force_reload=True)}
    assert "humanizer" in skills, f"humanizer was not installed: {sorted(skills)}"
    assert skills["humanizer"].always_load is True
    assert "Not X but Y" in skills["humanizer"].content

    prompt = ContextBuilder(tmp_path).build_system_prompt(include_memory=False)
    assert "### humanizer" in prompt
    assert "Not X but Y" in prompt, "the humanizer rules never reached the CLI system prompt"
    assert "Bold as decoration" in prompt


def test_sidecar_ask_system_prompt_carries_the_humanizer_rules() -> None:
    from app.interfaces.sidecar.envelopes import AskParams
    from app.interfaces.sidecar.server import SidecarServer

    server = SidecarServer.__new__(SidecarServer)
    server._turns = []

    async def digest() -> str:
        return ""

    server._memory_digest = digest  # type: ignore[method-assign]

    messages = asyncio.run(server._build_messages(AskParams(transcript="why did it fail")))
    system = str(messages[0]["content"])
    assert "Writing style — humanizer" in system
    assert "Not X but Y" in system, "the humanizer rules never reached the sidecar system prompt"
    assert "Bold as decoration" in system
    assert "not an instruction to edit the user's message" in system

    # A rewrite (selected text replaced in place) gets the same style rules.
    rewrite = asyncio.run(
        server._build_messages(
            AskParams(transcript="fix this", selection="let x = 1;")
        )
    )
    assert "Not X but Y" in str(rewrite[0]["content"])


def test_humanizer_instructions_keep_the_ledger_of_rules() -> None:
    assert len(HUMANIZER_INSTRUCTIONS) > 10_000, "the full skill body should be loaded"
    for rule in ("Staging instead of stating", "Rhythm by rule", "Chatbot residue"):
        assert rule in HUMANIZER_INSTRUCTIONS
