"""R3's transcript bar lives in the tree, not in the prose beside the numbers.

`docs/evidence/2026-12-11/stt-flash-attention/R4.md` records a `verdict: fail`
produced by a comparator that used to live only in `/tmp`. Nothing in the
repository could re-derive that line, so a re-run had to re-implement the rule
from the description and could silently widen or narrow it (review, PR #119
finding 1).

These tests pin the rule the bar wrote down *before* the measurement:

- case and edge punctuation are differences the bar allows;
- a word-boundary change (`engine start` → `EngineStart`) is a failure, because
  splitting camel case would be a rule invented after the number was known;
- the CLI's exit code is the verdict, so a re-run's `comparison:` line and the
  constant it feeds cannot drift;
- a broken run — a chunk with no counterpart — exits 2, so a half-copied tree
  cannot be read as a measured failure.

The comparator is imported the same way `test_verify_docs.py` imports its
script: by path, because the fixtures directory is not a package.
"""

from __future__ import annotations

import importlib.util
import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
SCRIPT = REPO / "shell" / "src-tauri" / "fixtures" / "stt" / "compare-transcripts.py"

SPEC = importlib.util.spec_from_file_location("compare_transcripts", SCRIPT)
compare_transcripts = importlib.util.module_from_spec(SPEC)
assert SPEC.loader is not None
SPEC.loader.exec_module(compare_transcripts)


def test_case_and_edge_punctuation_meet_the_bar() -> None:
    """The differences R4.md's four passing chunks show are allowed."""
    off = "Capture this. Hey there, it is hour five."
    on = "capture this hey there. It is hour five"
    result = compare_transcripts.compare(off, on)
    assert result["pass"], "case and punctuation are differences the bar allows"
    assert not result["byte_identical"], "the pair is not byte-identical, and that is fine"


def test_a_joined_word_boundary_fails_the_bar() -> None:
    """`chunk_03`'s case, the one difference that kept the constant `false`."""
    off = "So at engine start the back end search finds only the basic linear algebra."
    on = "So at EngineStart the back-end search finds only the basic linear algebra."
    result = compare_transcripts.compare(off, on)
    assert not result["pass"], (
        "`engine start` against `EngineStart` is a word-boundary change, not a case change; "
        "splitting camel case here would invent the rule after the number"
    )
    assert ("engine", "EngineStart") in result["differing"]

    hyphen = compare_transcripts.compare("the back end search", "the back-end search")
    assert not hyphen["pass"], (
        "the hyphen joins two tokens into one; stripping punctuation only at token "
        "edges does not split `back-end`, so it is a word-boundary change too"
    )
    assert hyphen["differing"] == [("back", "back-end"), ("end", "")]


def test_a_punctuation_only_token_disappears() -> None:
    """A comma on its own is punctuation, not a word."""
    assert compare_transcripts.normalise("one , two") == ["one", "two"]
    assert compare_transcripts.normalise("one, two") == ["one", "two"]


def test_the_cli_exit_code_is_the_verdict(tmp_path: Path) -> None:
    """Green pair exits 0, failing pair exits 1 — what a re-run reports."""
    pass_off, pass_on = tmp_path / "pass-off", tmp_path / "pass-on"
    fail_off, fail_on = tmp_path / "fail-off", tmp_path / "fail-on"
    for path in (pass_off, pass_on, fail_off, fail_on):
        path.mkdir()
    (pass_off / "chunk_01.txt").write_text("Capture this.")
    (pass_on / "chunk_01.txt").write_text("capture this")
    (fail_off / "chunk_01.txt").write_text("at engine start")
    (fail_on / "chunk_01.txt").write_text("at EngineStart")

    assert compare_transcripts.main(str(pass_off), str(pass_on)) == 0
    assert compare_transcripts.main(str(fail_off), str(fail_on)) == 1


def test_the_script_exits_with_its_verdict_when_run(tmp_path: Path) -> None:
    """The `__main__` wrapper, not just `main()`: usage, verdict and breakage.

    Calling `main()` in-process never touches the argc check or the `sys.exit`
    mapping, so a re-run's real exit code was unpinned (review, PR #119
    finding 3). One subprocess per outcome pins the code a reader sees.
    """
    pass_off, pass_on = tmp_path / "pass-off", tmp_path / "pass-on"
    fail_off, fail_on = tmp_path / "fail-off", tmp_path / "fail-on"
    for path in (pass_off, pass_on, fail_off, fail_on):
        path.mkdir()
    (pass_off / "chunk_01.txt").write_text("Capture this.")
    (pass_on / "chunk_01.txt").write_text("capture this")
    (fail_off / "chunk_01.txt").write_text("at engine start")
    (fail_on / "chunk_01.txt").write_text("at EngineStart")

    def run(*args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, str(SCRIPT), *args], capture_output=True, text=True
        )

    passed = run(str(pass_off), str(pass_on))
    assert passed.returncode == 0
    assert "comparison: pass" in passed.stdout

    failed = run(str(fail_off), str(fail_on))
    assert failed.returncode == 1
    assert "comparison: fail" in failed.stdout

    usage = run(str(pass_off))
    assert usage.returncode == 2
    assert "usage:" in usage.stderr


def test_a_chunk_with_no_counterpart_is_a_broken_run_not_a_failure(tmp_path: Path) -> None:
    """Exit 2, so a half-copied run cannot be read as a measured failure.

    The docstring promised 2 for an empty off directory, but a chunk present in
    off and missing from on raised `FileNotFoundError` and left the process on
    exit 1 — the same code the tool reports for a chunk that really failed the
    bar (review, PR #119 finding 1).
    """
    off, on = tmp_path / "off", tmp_path / "on"
    off.mkdir()
    on.mkdir()
    (off / "chunk_01.txt").write_text("Capture this.")
    (on / "chunk_01.txt").write_text("capture this")
    (off / "chunk_02.txt").write_text("at engine start")

    assert compare_transcripts.main(str(off), str(on)) == 2


def test_a_boundary_shift_does_not_invent_pairs_for_the_tail() -> None:
    """`chunk_03`'s report names its two real differences and stops there.

    The old positional zip compared `the` against `EngineStart` and dropped the
    off arm's last two tokens, so the printed pair list misdescribed the
    difference a reader was asked to judge (review, PR #119 finding 4). Aligned,
    the list is the two joins the bar rejects — and the two off-arm tokens the
    camel case swallowed, shown against an empty right side because they have no
    partner, not because they were dropped.
    """
    off = "So at engine start the back end search finds only the basic linear algebra."
    on = "So at EngineStart the back-end search finds only the basic linear algebra."
    assert compare_transcripts.compare(off, on)["differing"] == [
        ("engine", "EngineStart"),
        ("start", ""),
        ("back", "back-end"),
        ("end", ""),
    ]


def test_the_committed_transcripts_reproduce_the_recorded_verdict() -> None:
    """R4.md's `comparison: fail` is re-derivable from the tree, offline.

    The transcripts the bar read were only in `/tmp` when the evidence was
    written, so the verdict could be checked only by trusting the prose next to
    it. They are committed beside the record now (5.4 KB per arm, synthetic
    `say` speech from `make-fixtures.sh`), and this test holds the rule to them:
    exactly one chunk fails, and it is `chunk_03`.
    """
    evidence = REPO / "docs" / "evidence" / "2026-12-11" / "stt-flash-attention"
    off, on = evidence / "transcripts" / "off", evidence / "transcripts" / "on"
    chunks = sorted(p.stem for p in off.glob("*.txt"))
    assert len(chunks) == 10, f"the record is ten chunks, found {chunks}"

    failing = [
        chunk
        for chunk in chunks
        if not compare_transcripts.compare(
            (off / f"{chunk}.txt").read_text(), (on / f"{chunk}.txt").read_text()
        )["pass"]
    ]
    assert failing == ["chunk_03"], (
        "R4.md records nine passing chunks and one failure; a different set means the "
        "bar or the transcripts moved, and the recorded verdict no longer describes them"
    )
    assert compare_transcripts.main(str(off), str(on)) == 1


def test_an_empty_off_directory_is_not_a_pass(tmp_path: Path) -> None:
    """No transcripts measured is a distinct failure, never a silent green."""
    (tmp_path / "off").mkdir()
    (tmp_path / "on").mkdir()
    assert compare_transcripts.main(str(tmp_path / "off"), str(tmp_path / "on")) == 2
