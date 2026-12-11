#!/usr/bin/env python3
"""R3's bar: same words, same order, differences only in case or punctuation.

Reads two directories of transcripts (flash off, flash on), one `<chunk>.txt`
per chunk, and prints a per-chunk verdict plus the tokens that actually differ.
It is the comparator that produced

    docs/evidence/2026-12-11/stt-flash-attention/R4.md

so a re-run applies the rule the bar wrote down instead of re-implementing it
from the prose next to the numbers (review, PR #119 finding 1).

    python3 shell/src-tauri/fixtures/stt/compare-transcripts.py <off-dir> <on-dir>

Exit 0 when every chunk meets the bar, 1 when any chunk does not, 2 when the run
is broken — the off directory holds no transcript, or a chunk in it has no
counterpart in the on directory — so a broken re-run can never be read as a
measured failure (review, PR #119 finding 1). The rule is deliberately narrow
and does not grow after a number is known:

- casefold each whitespace token and strip punctuation from its edges;
- drop a token that is nothing but punctuation (a comma added or removed is a
  punctuation difference, not a word one);
- require the two token sequences to be equal. A difference in word
  *boundaries* — `engine start` against `EngineStart` — is not a case or
  punctuation difference under this reading; splitting camel case would be a
  new rule invented after the number, and `tests/unit/test_stt_transcript_bar.py`
  pins that it is still a failure.
"""
import difflib
import pathlib
import sys

PUNCT = set(".,;:!?\"'`‘’“”()[]{}<>-–—/\\…")


def normalise(transcript: str) -> list[str]:
    """Casefold each word and strip punctuation from its edges.

    A token that is nothing but punctuation disappears.
    """
    words = []
    for token in transcript.split():
        stripped = token.strip("".join(PUNCT))
        if not stripped:
            continue
        words.append(stripped.casefold())
    return words


def differing_tokens(raw_off: list[str], raw_on: list[str]) -> list[tuple[str, str]]:
    """The token pairs that actually differ, aligned, not zipped positionally.

    A positional zip cascades after the first word-boundary shift: every later
    token is compared against the wrong partner and the tail of the longer arm
    drops off, so `chunk_03` reported invented pairs for words the two arms
    spell identically (review, PR #119 finding 4). `SequenceMatcher` aligns the
    equal runs first and pairs only what it replaced; a token with no partner
    on the other side appears as `""` on the missing side.
    """
    pairs: list[tuple[str, str]] = []
    matcher = difflib.SequenceMatcher(a=raw_off, b=raw_on, autojunk=False)
    for tag, i1, i2, j1, j2 in matcher.get_opcodes():
        if tag == "equal":
            continue
        left, right = raw_off[i1:i2], raw_on[j1:j2]
        for i in range(max(len(left), len(right))):
            pairs.append(
                (left[i] if i < len(left) else "", right[i] if i < len(right) else "")
            )
    return pairs


def compare(off_text: str, on_text: str) -> dict:
    """The bar applied to one pair of transcripts."""
    off_words, on_words = normalise(off_text), normalise(on_text)
    same_order = off_words == on_words
    raw_off, raw_on = off_text.split(), on_text.split()
    differing = differing_tokens(raw_off, raw_on)
    return {
        "pass": same_order,
        "byte_identical": off_text == on_text,
        "words_off": len(raw_off),
        "words_on": len(raw_on),
        "differing": differing,
    }


def main(off_dir: str, on_dir: str) -> int:
    off_dir, on_dir = pathlib.Path(off_dir), pathlib.Path(on_dir)
    chunks = sorted(p.stem for p in off_dir.glob("*.txt"))
    if not chunks:
        print("no transcripts found", file=sys.stderr)
        return 2
    unmatched = [chunk for chunk in chunks if not (on_dir / f"{chunk}.txt").is_file()]
    if unmatched:
        print(
            f"no transcript in {on_dir} for: {', '.join(unmatched)}",
            file=sys.stderr,
        )
        return 2
    all_pass = True
    for chunk in chunks:
        off_text = (off_dir / f"{chunk}.txt").read_text()
        on_text = (on_dir / f"{chunk}.txt").read_text()
        result = compare(off_text, on_text)
        all_pass &= result["pass"]
        print(
            f"{chunk}: {'pass' if result['pass'] else 'FAIL'}"
            f"  byte_identical={result['byte_identical']}"
        )
        if not result["byte_identical"]:
            print(
                f"  words off={result['words_off']} on={result['words_on']}"
                f"  differing tokens={result['differing']}"
            )
            print(f"  same word sequence under the bar: {result['pass']}")
    print(f"comparison: {'pass' if all_pass else 'fail'}")
    return 0 if all_pass else 1


if __name__ == "__main__":
    if len(sys.argv) != 3:
        print(f"usage: {sys.argv[0]} <off-dir> <on-dir>", file=sys.stderr)
        sys.exit(2)
    sys.exit(main(sys.argv[1], sys.argv[2]))
