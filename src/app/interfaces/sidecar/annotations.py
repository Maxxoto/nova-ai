"""Draw operations: the answer's second channel (R1 of
``docs/prd/annotate-the-screen.md``).

The model never paints. It says what to draw as data, and the shell owns every
pixel. This module is the one place that decides what a well-formed operation
is — a closed shape vocabulary, coordinates normalised to the capture, a colour
and width token from a fixed palette, and a lifetime — so anything the
vocabulary cannot name is refused here instead of being drawn approximately
over the user's screen.

The wire format is one fenced block at the end of the answer::

    ```draw
    [{"shape": "arrow", "start": [0.31, 0.42], "end": [0.55, 0.60]}]
    ```

Coordinates are 0..1 against the capture's own pixels, ``[0, 0]`` its top-left
corner. They are normalised because the model is shown a 1568-px-wide resample
(``capture_image.py:39``) while the user's display is wider and may be one of
several: a pixel coordinate from the model would point at the wrong thing, so
the shell maps the normalised pair through the same CG -> AppKit flip the panel
uses (``panel.rs:163``, R3).

SVG, HTML, pixel rectangles and images are not representable in this schema,
and a block that contains them is dropped rather than forwarded: a generated
document can lay out anything, including something that reads as system UI,
which a closed set of six shapes cannot.
"""

from __future__ import annotations

import json
import re
from dataclasses import dataclass
from typing import Annotated, Literal

from pydantic import BaseModel, ConfigDict, Field, ValidationError, model_validator

#: The six shapes the vocabulary allows. Anything else is not drawn.
SHAPES: tuple[str, ...] = ("line", "arrow", "circle", "rect", "label", "spotlight")

#: Colour tokens. R5 turns these into real values from ``Settings``; the parser
#: only guarantees that whatever the shell receives is one of them.
COLORS: tuple[str, ...] = ("red", "amber", "green", "blue", "white")

#: Stroke-width tokens, resolved by the shell.
WIDTHS: tuple[str, ...] = ("thin", "medium", "thick")

#: A lifetime long enough to be seen and short enough not to become a scrawl.
DEFAULT_TTL_MS = 6000
MIN_TTL_MS = 500
MAX_TTL_MS = 30_000

#: Bound on one answer's block, so a runaway model cannot paper over the screen.
MAX_OPS = 24

#: A label is a tag for the drawing, not a paragraph.
MAX_LABEL_CHARS = 80

Shape = Literal["line", "arrow", "circle", "rect", "label", "spotlight"]
ColorToken = Literal["red", "amber", "green", "blue", "white"]
WidthToken = Literal["thin", "medium", "thick"]

#: One normalised axis: 0..1 against the capture, refused outside it.
Coord = Annotated[float, Field(ge=0.0, le=1.0)]
#: A point on the capture. The pair, never a pixel, never three numbers.
Point = tuple[Coord, Coord]
Radius = Annotated[float, Field(gt=0.0, le=1.0)]

#: Which geometric fields a shape carries, and therefore which it may not.
_GEOMETRY: dict[str, tuple[str, ...]] = {
    "line": ("start", "end"),
    "arrow": ("start", "end"),
    "rect": ("start", "end"),
    "circle": ("center", "radius"),
    "spotlight": ("center", "radius"),
    "label": ("at", "text"),
}
_ALL_GEOMETRY = ("start", "end", "center", "radius", "at", "text")

_FENCE = re.compile(r"```[ \t]*(?:draw|draw_ops)[ \t]*\r?\n(.*?)```", re.DOTALL | re.IGNORECASE)
#: An opening draw fence with no closing fence: a truncated answer. The partial
#: JSON is data that never became an op, so it must not stay in the prose either.
_OPEN_FENCE = re.compile(
    r"```[ \t]*(?:draw|draw_ops)[ \t]*(?:\r?\n.*)?\Z",
    re.DOTALL | re.IGNORECASE,
)


class DrawOp(BaseModel):
    """One typed draw operation.

    ``extra="forbid"`` is the point: a block that carries an ``svg`` or ``html``
    key, or a coordinate field the shape does not use, is not an operation and
    fails validation instead of leaking a payload to the shell.
    """

    model_config = ConfigDict(extra="forbid", frozen=True)

    shape: Shape
    color: ColorToken = "red"
    width: WidthToken = "medium"
    ttl_ms: int = Field(default=DEFAULT_TTL_MS, ge=MIN_TTL_MS, le=MAX_TTL_MS)

    start: Point | None = None
    end: Point | None = None
    center: Point | None = None
    radius: Radius | None = None
    at: Point | None = None
    text: str | None = None

    @model_validator(mode="after")
    def _only_the_fields_its_shape_uses(self) -> "DrawOp":
        needed = _GEOMETRY[self.shape]
        missing = [name for name in needed if getattr(self, name) is None]
        if missing:
            raise ValueError(f"{self.shape} needs {', '.join(missing)}")
        extra = [
            name
            for name in _ALL_GEOMETRY
            if name not in needed and getattr(self, name) is not None
        ]
        if extra:
            raise ValueError(f"{self.shape} does not carry {', '.join(extra)}")
        if self.text is not None:
            if len(self.text) > MAX_LABEL_CHARS:
                raise ValueError(f"label over {MAX_LABEL_CHARS} characters")
            # A label is drawn as text and never parsed, but a label that looks
            # like markup means the model tried to emit a document: refuse it
            # rather than forward the shape of one.
            if "<" in self.text or ">" in self.text:
                raise ValueError("label carries markup")
        return self

    def to_payload(self) -> dict[str, object]:
        """The JSON the shell receives: this shape's fields, and nothing else.

        Only fields the model actually named are emitted: an omitted colour,
        width or lifetime is the shell's cue to apply the person's configured
        style, while an explicit choice (even ``red`` or 6000) survives it.
        """
        return self.model_dump(mode="json", exclude_none=True, exclude_unset=True)


@dataclass(frozen=True)
class ParsedDraw:
    """An answer split into prose and draw operations."""

    text: str
    ops: tuple[DrawOp, ...] = ()
    #: Operations refused this turn — counted, never drawn. R2 surfaces the
    #: count; the parser is the only place an op can be refused.
    dropped: int = 0


def parse_draw_ops(answer: str) -> ParsedDraw:
    """Split the prose answer from its ``draw`` block.

    Every op is validated on its own, so one malformed entry costs that entry
    and not the drawing. The block itself never reaches the panel: the prose is
    what the answer says, the ops are what it points at.
    """
    ops: list[DrawOp] = []
    dropped = 0
    spans: list[tuple[int, int]] = []
    seen_blocks: set[str] = set()
    for match in _FENCE.finditer(answer):
        spans.append(match.span())
        if match.group(1) in seen_blocks:
            # The same block repeated carries no new drawing: parse it once
            # instead of duplicating its ops (and its spoken labels).
            continue
        seen_blocks.add(match.group(1))
        try:
            body = json.loads(match.group(1))
        except (json.JSONDecodeError, TypeError):
            dropped += 1
            continue
        if not isinstance(body, list):
            dropped += 1
            continue
        for item in body:
            if len(ops) >= MAX_OPS:
                dropped += 1
                continue
            try:
                ops.append(DrawOp.model_validate(item))
            except ValidationError:
                dropped += 1
    # Strip each matched block by its own span so the prose removal names the
    # block that matched, never every copy of its text at once.
    prose_parts: list[str] = []
    cursor = 0
    for start, end in spans:
        prose_parts.append(answer[cursor:start])
        cursor = end
    prose_parts.append(answer[cursor:])
    prose = "".join(prose_parts)
    # A truncated answer can end mid-block. The complete blocks are gone; a
    # remaining opening fence is a partial draw block, not prose, so strip it
    # and count it like any other refused block instead of printing raw JSON.
    truncated = _OPEN_FENCE.search(prose)
    if truncated is not None:
        prose = prose[: truncated.start()]
        dropped += 1
    prose = re.sub(r"\n{3,}", "\n\n", prose).strip()
    return ParsedDraw(text=prose, ops=tuple(ops), dropped=dropped)


#: Appended to the system prompt so the model knows the channel exists. The
#: vocabulary is described once, here, next to the code that enforces it.
DRAW_OPS_INSTRUCTIONS = f"""\
You may also answer by drawing. When the question is *where* or *which one*,
keep your text short and add one fenced block at the end, containing only JSON:

```draw
[{{"shape": "arrow", "start": [0.31, 0.42], "end": [0.55, 0.60]}}]
```

Shapes: {", ".join(SHAPES)}. Coordinates are normalised 0..1 against the
screenshot: [0, 0] is its top-left corner, [1, 1] the bottom-right — never
pixels. line, arrow and rect take "start" and "end"; circle and spotlight take
"center" and "radius"; label takes "at" and "text". "color" is one of
{", ".join(COLORS)}; "width" is one of {", ".join(WIDTHS)}; "ttl_ms" is
{MIN_TTL_MS}-{MAX_TTL_MS}. Omit "color", "width" or "ttl_ms" to use the
user's configured style; include one only when you deliberately choose it.
Emit at most {MAX_OPS} operations. Never emit SVG,
HTML, an image or a pixel rectangle: anything outside this vocabulary is
dropped, and a drawing the user cannot trust is worse than none."""
