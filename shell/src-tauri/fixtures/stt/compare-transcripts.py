#!/usr/bin/env python3
"""R3's bar: same words, same order, differences only in case or punctuation.

Reads two directories of transcripts (flash off, flash on), one `<chunk>.txt`
per chunk, and prints a per-chunk verdict plus the tokens that actually differ.
It is the comparator that produced

    docs/evidence/2026-12-11/stt-flash-attention/R4.md

so a re-run applies the rule the bar wrote down instead of re-implementing it
from the prose next to the numbers (review, PR #119 finding 1).

    python3 shell/src-tauri/fixtures/stt/compare-transcripts.py <off-dir> <on-dir>

Exit 0 when every chunk meets the bar, 1 when any chunk does not, 2 when the
off directory holds no transcript. The rule is deliberately narrow and does not
grow after a number is known:

- casefold each whitespace token and strip punctuation from its edges;
- drop a token that is nothing but punctuation (a comma added or removed is a
  punctuation difference, not a word one);
- require the two token sequences to be equal. A difference in word
  *boundaries* — `engine start` against `EngineStart` — is not a case or
  punctuation difference under this reading; splitting camel case would be a
  new rule invented after the number, and `tests/unit/test_stt_transcript_bar.py`
  pins that it is still a failure.
"""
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


def compare(off_text: str, on_text: str) -> dict:
    """The bar applied to one pair of transcripts."""
    off_words, on_words = normalise(off_text), normalise(on_text)
    same_order = off_words == on_words
    raw_off, raw_on = off_text.split(), on_text.split()
    differing = [(a, b) for a, b in zip(raw_off, raw_on) if a != b]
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
