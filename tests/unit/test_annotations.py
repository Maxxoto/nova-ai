"""R1 of ``docs/prd/annotate-the-screen.md``: the answer's second channel.

The model cannot paint, so it emits draw operations as data and the shell draws
them. These tests guard both halves of R1: the parser produces the closed,
typed, normalised op set, and the sidecar hands that set to the shell in the
ask result — beside the prose, never inside it, and never as SVG, HTML or
pixels.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

from app.interfaces.sidecar.annotations import (
    DRAW_OPS_INSTRUCTIONS,
    SHAPES,
    parse_draw_ops,
)

REPO_ROOT = Path(__file__).resolve().parents[2]

# What a well-formed answer looks like: prose, then one fenced block.
ANSWER = """\
It is the slanted side, opposite the right angle.

```draw
[
  {"shape": "arrow", "start": [0.31, 0.42], "end": [0.55, 0.6],
   "color": "red", "width": "medium", "ttl_ms": 6000},
  {"shape": "label", "at": [0.55, 0.6], "text": "hypotenuse",
   "color": "red", "width": "medium", "ttl_ms": 6000}
]
```"""


def test_the_parser_strips_the_block_and_keeps_typed_ops() -> None:
    drawn = parse_draw_ops(ANSWER)
    # The block is data, not words: none of it reaches the panel's text.
    assert "```" not in drawn.text and "shape" not in drawn.text
    assert drawn.text == "It is the slanted side, opposite the right angle."
    assert [op.shape for op in drawn.ops] == ["arrow", "label"]
    arrow, label = drawn.ops
    assert arrow.start == (0.31, 0.42) and arrow.end == (0.55, 0.6)
    assert label.at == (0.55, 0.6) and label.text == "hypotenuse"
    assert {op.color for op in drawn.ops} == {"red"}
    assert {op.width for op in drawn.ops} == {"medium"}
    assert {op.ttl_ms for op in drawn.ops} == {6000}
    assert drawn.dropped == 0


def test_the_instructions_name_every_shape() -> None:
    """The prompt is the model's only description of the vocabulary."""
    for shape in SHAPES:
        assert shape in DRAW_OPS_INSTRUCTIONS
    assert "normalised 0..1" in DRAW_OPS_INSTRUCTIONS
    assert "pixels" in DRAW_OPS_INSTRUCTIONS
    assert "Omit" in DRAW_OPS_INSTRUCTIONS


def _scripted_ask(items: list[dict]) -> dict[str, object]:
    """Run one real sidecar ask against a scripted LLM and return its result."""
    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        script = root / "script.json"
        script.write_text(json.dumps(items), encoding="utf-8")
        env = {
            **os.environ,
            "PYTHONPATH": str(REPO_ROOT / "src"),
            "RUOXI_UPSTREAM_TIMEOUT_S": "0.5",
            "RUOXI_LLM_MOCK": "",
            "RUOXI_LLM_SCRIPT": str(script),
            "RUOXI_LLM_BASE_URL": "http://127.0.0.1:9",
            "RUOXI_LLM_API_KEY": "sk-test",
            "RUOXI_WORKSPACE": str(root / "ws"),
        }
        proc = subprocess.Popen(
            [sys.executable, "-m", "app.interfaces.sidecar"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
            env=env,
            cwd=REPO_ROOT,
        )
        try:
            assert proc.stdin is not None and proc.stdout is not None

            def send(payload: dict[str, object]) -> None:
                assert proc.stdin is not None
                proc.stdin.write(json.dumps(payload) + "\n")
                proc.stdin.flush()

            send({"jsonrpc": "2.0", "id": 1, "method": "ping"})
            asked = False
            for _ in range(400):
                line = proc.stdout.readline()
                assert line, "sidecar closed stdout before answering"
                msg = json.loads(line)
                # The brain asks the shell for context mid-turn; an unanswered
                # upstream request would stall the turn until its timeout.
                if isinstance(msg.get("id"), str):
                    send({"jsonrpc": "2.0", "id": msg["id"], "result": {}})
                elif msg.get("id") == 1 and not asked:
                    asked = True
                    send(
                        {
                            "jsonrpc": "2.0",
                            "id": 2,
                            "method": "session.ask",
                            "params": {
                                "transcript": "where is the hypotenuse",
                                "capture_ids": [],
                            },
                        }
                    )
                elif msg.get("id") == 2:
                    assert "result" in msg, f"ask failed: {msg.get('error')}"
                    return msg["result"]
            raise AssertionError("no answer to session.ask")
        finally:
            proc.kill()
            proc.wait(timeout=10)


def test_emits_only_the_style_fields_the_model_named() -> None:
    """An omitted style is the settings' cue; an explicit red survives them."""
    answer = """\
Pointed at it.

```draw
[
  {"shape": "arrow", "start": [0.1, 0.1], "end": [0.2, 0.2]},
  {"shape": "line", "start": [0.1, 0.1], "end": [0.3, 0.3],
   "color": "red", "ttl_ms": 6000}
]
```"""
    result = _scripted_ask([{"content": answer, "tool_calls": []}])
    plain, chosen = result["draw_ops"]
    assert "color" not in plain and "width" not in plain and "ttl_ms" not in plain
    assert chosen["color"] == "red"
    assert chosen["ttl_ms"] == 6000
    assert "width" not in chosen


def test_parses_the_draw_ops_from_the_scripted_answer() -> None:
    """R1: the ask result carries `draw_ops` — typed, normalised, no markup."""
    result = _scripted_ask([{"content": ANSWER, "tool_calls": []}])

    ops = result["draw_ops"]
    assert isinstance(ops, list) and [op["shape"] for op in ops] == ["arrow", "label"]

    arrow, label = ops
    # Normalised 0..1 coordinates, not pixels: every number is on the capture.
    assert arrow["start"] == [0.31, 0.42] and arrow["end"] == [0.55, 0.6]
    assert label["at"] == [0.55, 0.6] and label["text"] == "hypotenuse"
    for point in (arrow["start"], arrow["end"], label["at"]):
        assert all(0.0 <= value <= 1.0 for value in point)
    for op in ops:
        assert set(op) <= {
            "shape", "color", "width", "ttl_ms",
            "start", "end", "center", "radius", "at", "text",
        }
        assert op["color"] in {"red", "amber", "green", "blue", "white"}
        assert op["width"] in {"thin", "medium", "thick"}
        assert 500 <= op["ttl_ms"] <= 30_000

    # The channel is data, never a document: no SVG, HTML or pixel payload made
    # it through, and the prose the panel shows has no block in it.
    assert "<" not in json.dumps(ops) and ">" not in json.dumps(ops)
    answer = str(result["answer"])
    assert answer == "It is the slanted side, opposite the right angle."


BAD_ANSWER = """\
Here is the shape, with a few entries that cannot be trusted.

```draw
[
  {"shape": "arrow", "start": [0.31, 0.42], "end": [0.55, 0.6],
   "color": "red", "width": "medium", "ttl_ms": 6000},
  {"shape": "arrow", "start": [1.25, 0.42], "end": [0.55, 0.6]},
  {"shape": "triangle", "start": [0.1, 0.1], "end": [0.2, 0.2]},
  {"shape": "line", "start": [0.1, 0.1]}
]
```"""


def test_strips_a_truncated_draw_block_from_the_prose() -> None:
    """A cut-off block is data too: it must not print raw JSON in the panel."""
    truncated = 'The arrow points here.\n\n```draw\n[{"shape": "arrow", "start": [0.1,'
    drawn = parse_draw_ops(truncated)
    assert drawn.text == "The arrow points here."
    assert drawn.ops == ()
    assert drawn.dropped == 1
    assert "```" not in drawn.text and "shape" not in drawn.text


def test_strips_an_unclosed_draw_block_with_prose_after_it() -> None:
    """An unclosed block takes trailing prose with it instead of leaking JSON."""
    unclosed = (
        'The arrow points here.\n\n```draw\n[{"shape": "arrow", '
        '"start": [0.1, 0.1], "end": [0.2, 0.2]}\nand then some prose.'
    )
    drawn = parse_draw_ops(unclosed)
    assert drawn.text == "The arrow points here."
    assert drawn.ops == ()
    assert drawn.dropped == 1
    assert "```" not in drawn.text and "shape" not in drawn.text


def test_drops_an_op_outside_the_screen() -> None:
    """R2: malformed, out-of-range and unknown ops are dropped and counted."""
    drawn = parse_draw_ops(BAD_ANSWER)
    assert [op.shape for op in drawn.ops] == ["arrow"]
    assert drawn.dropped == 3

    result = _scripted_ask([{"content": BAD_ANSWER, "tool_calls": []}])
    assert [op["shape"] for op in result["draw_ops"]] == ["arrow"]
    assert result["draw_ops_dropped"] == 3


def test_removes_two_identical_draw_blocks_once_each() -> None:
    """Two identical blocks are each stripped once, not both on the first match."""
    block = '```draw\n[{"shape": "rect", "start": [0.1, 0.1], "end": [0.2, 0.2]}]\n```'
    drawn = parse_draw_ops(f"before\n\n{block}\n\nafter\n\n{block}")
    assert drawn.text == "before\n\nafter"
    assert len(drawn.ops) == 1
    assert drawn.dropped == 0



def test_an_omitted_style_is_left_off_the_wire() -> None:
    """No choice is absent, while an explicit default is the model's choice."""
    omitted = parse_draw_ops(
        '```draw\n[{"shape": "arrow", "start": [0.1, 0.1], "end": [0.2, 0.2]}]\n```'
    )
    payload = omitted.ops[0].to_payload()
    assert payload == {
        "shape": "arrow",
        "start": [0.1, 0.1],
        "end": [0.2, 0.2],
    }

    explicit = parse_draw_ops(
        '```draw\n[{"shape": "arrow", "start": [0.1, 0.1], "end": [0.2, 0.2], '
        '"color": "red", "width": "medium", "ttl_ms": 6000}]\n```'
    )
    chosen = explicit.ops[0].to_payload()
    assert chosen["color"] == "red"
    assert chosen["width"] == "medium"
    assert chosen["ttl_ms"] == 6000


def test_strips_each_draw_block_by_its_own_span() -> None:
    first = '```draw\n[{"shape": "arrow", "start": [0.1, 0.1], "end": [0.2, 0.2]}]\n```'
    second = '```draw\n[{"shape": "rect", "start": [0.3, 0.3], "end": [0.4, 0.4]}]\n```'
    drawn = parse_draw_ops(f"first\n\n{first}\n\nbetween\n\n{second}\n\nlast")
    assert drawn.text == "first\n\nbetween\n\nlast"
    assert len(drawn.ops) == 2


def test_keeps_an_unfenced_echo_of_a_draw_block_in_the_prose() -> None:
    payload = '[{"shape": "arrow", "start": [0.1, 0.1], "end": [0.2, 0.2]}]'
    block = f"```draw\n{payload}\n```"
    drawn = parse_draw_ops(f"Answer: {payload}\n\n{block}")
    assert drawn.text == f"Answer: {payload}"
    assert len(drawn.ops) == 1
