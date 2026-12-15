"""The refusal Settings shows must be the one the shell says.

`voice.rs` refuses a `(model, language)` pair before a model loads, and the
Settings voice row repeats that sentence so the pair is refused before a
recording starts rather than after it fails (PRD `transcribe-my-language` R3 and
R5). The sentence is therefore written twice, in two languages that never import
each other: a reworded one side is a row that promises something the shell does
not do, and nothing at build time notices.

This test is the join. It reads the format string the shell refuses with and the
template the row renders, turns each into one shape — every interpolation is the
same placeholder — and fails when the wording differs. It reads two files and
runs nothing, so it is deterministic and needs neither a model nor a browser.
"""

from __future__ import annotations

import re
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
SHELL = REPO / "shell" / "src-tauri" / "src" / "voice.rs"
ROW = REPO / "shell" / "ui" / "src" / "components" / "models" / "ModelRows.tsx"

#: The one sentence both sides own: it names the model, the language, and the
#: alternative that would work. Anything naming no alternative ("serves no
#: language a transcript can be taken in") belongs to the shell alone.
NAMES_AN_ALTERNATIVE = "only."
#: Rust's `{}` / `{model}` and TypeScript's `${serves}` are the same hole.
RUST_HOLE = re.compile(r"\{[^{}]*\}")
TS_HOLE = re.compile(r"\$\{[^{}]*\}")
#: A Rust string continued over two source lines joins into one sentence.
RUST_CONTINUATION = re.compile(r"\\\n\s*")
#: A Rust `format!` literal that starts with the model it refuses.
RUST_LITERAL = re.compile(r'"(\{model\} cannot transcribe.*?)"', re.DOTALL)
#: A TypeScript template literal, backticks included.
TS_TEMPLATE = re.compile(r"`([^`]*)`", re.DOTALL)


def one_line(text: str) -> str:
    """The sentence with its runs of whitespace collapsed, so indentation is not a finding."""
    return " ".join(text.split())


def rust_refusal(source: str) -> str:
    """The shell's refusal that names an alternative language, as one shape."""
    for literal in RUST_LITERAL.findall(source):
        sentence = RUST_CONTINUATION.sub(" ", literal)
        if NAMES_AN_ALTERNATIVE in sentence:
            return one_line(RUST_HOLE.sub("<hole>", sentence))
    raise AssertionError(f"{SHELL} has no refusal that names an alternative language")


def row_refusal(source: str) -> str:
    """The sentence the Settings row renders for a pair it cannot use, as one shape."""
    for template in TS_TEMPLATE.findall(source):
        if "cannot transcribe" in template and NAMES_AN_ALTERNATIVE in template:
            return one_line(TS_HOLE.sub("<hole>", template))
    raise AssertionError(f"{ROW} has no refusal that names an alternative language")


def test_the_row_repeats_the_shells_refusal_word_for_word() -> None:
    shell = rust_refusal(SHELL.read_text(encoding="utf-8"))
    row = row_refusal(ROW.read_text(encoding="utf-8"))

    assert row == shell, (
        "Settings and the shell must refuse a pair in the same words, or the row "
        "promises something the shell does not do.\n"
        f"  Settings: {row}\n"
        f"  Shell:    {shell}"
    )


def test_the_two_sentences_still_name_the_model_the_language_and_the_alternative() -> None:
    """A tie that passes on two equally empty sentences would prove nothing."""
    refused = rust_refusal(SHELL.read_text(encoding="utf-8"))
    assert refused.count("<hole>") == 4, refused
    for word in ("cannot transcribe", "it serves", "only.", "Pick a Whisper model"):
        assert word in refused, f"{word!r} is what makes the refusal actionable: {refused}"
