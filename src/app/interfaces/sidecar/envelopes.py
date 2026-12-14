"""JSON-RPC envelopes for the shell <-> brain IPC (RFC-0002 §4.6).

Transport: newline-delimited JSON over stdio. Versioned via ``proto_ver`` so
the contract can evolve without breaking the shell (M0: version 1).
"""

from __future__ import annotations

from enum import IntEnum
from typing import Literal

from pydantic import BaseModel, Field, field_validator

PROTO_VER = 1
JSONRPC = "2.0"


class RpcError(BaseModel):
    """JSON-RPC error object."""

    code: int
    message: str
    data: dict[str, str] | None = None


class RpcRequest(BaseModel):
    """Inbound request from the shell."""

    jsonrpc: Literal["2.0"]
    id: int
    method: str
    params: dict[str, object] = Field(default_factory=dict)


class RpcResponse(BaseModel):
    """Outbound response to a request."""

    jsonrpc: Literal["2.0"] = "2.0"
    id: int
    result: dict[str, object] | None = None
    error: RpcError | None = None


class RpcNotification(BaseModel):
    """Outbound notification (no id, fire-and-forget)."""

    jsonrpc: Literal["2.0"] = "2.0"
    method: str
    params: dict[str, object] = Field(default_factory=dict)


class ErrorCode(IntEnum):
    """Server-defined error codes (JSON-RPC reserved range -32000..-32099)."""

    ABORTED = -32000
    BUSY = -32001
    METHOD_NOT_FOUND = -32601
    INVALID_PARAMS = -32602
    INTERNAL = -32603


class WatchFrame(BaseModel):
    """One frame of a watched window, as the shell holds it (R3 of
    ``docs/prd/coach-the-game.md``).

    A watched frame never reaches the capture store, so there is no id to look
    up and no file to read: the shell sends the PNG bytes inline, oldest first,
    and the size/tick are the watch's own record of when it was taken.
    """

    png_b64: str
    w_px: int = 0
    h_px: int = 0
    at_ms: int = 0


class AskParams(BaseModel):
    """Params for ``session.ask``.

    ``selection`` is the text the user had selected in the app they captured,
    read by the shell when the ask went out (R4 of
    ``docs/prd/write-the-answer-in-place.md``). It is the text the answer
    rewrites, so it travels as context, not as part of the question.

    ``frames`` is what a coach ask carries instead of ``capture_ids``: the last
    few seconds of the window being watched, in memory, so the answer is about
    what the user just saw rather than about a screenshot they had to aim.
    """

    transcript: str = Field(min_length=1)
    capture_ids: list[str] = Field(default_factory=list)
    mode: Literal["ask", "save"] = "ask"
    selection: str | None = None
    frames: list[WatchFrame] = Field(default_factory=list)
    # The Settings switch, sent by the shell (R1 of
    # ``docs/prd/make-the-answer-length-count.md``). ``length`` below is the
    # only reader: an unrecognised value must not reach the prompt as itself.
    answer_length: str = "short"

    @property
    def length(self) -> str:
        """``"normal"`` or ``"short"``; anything else is ``"short"``."""
        return "normal" if self.answer_length.strip().lower() == "normal" else "short"


class ResearchParams(BaseModel):
    """Params for ``research.start``.

    The question is the user's; the step budget is not a caller's choice. It is
    declared by the job (``sidecar/research.py``) so an aborted or overlong job
    is a number a review can see, never one the shell can raise for a keystroke.
    """

    question: str = Field(min_length=1)

    @field_validator("question")
    @classmethod
    def question_must_not_be_blank(cls, v: str) -> str:
        """A whitespace-only question is not a question.

        ``min_length=1`` lets ``"   "`` through, and the job it built used to
        raise before the caller's ``try``, so the request was never answered and
        the sidecar stayed ``busy`` until restart. Refusing it here is the
        protocol boundary's job: the shell is told INVALID_PARAMS.
        """
        if not v.strip():
            raise ValueError("a research job needs a question")
        return v
