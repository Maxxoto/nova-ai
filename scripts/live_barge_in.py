#!/usr/bin/env python3
"""Barge-in for Ruoxi live conversation (R5, RFC-0034 §4.2/§4.3).

When the user starts speaking while the assistant is talking, the live session
must:

- stop playback immediately (within 200 ms, RFC-0034 §4.3);
- discard queued TTS audio and any late chunk that was already in flight from
  the TTS stream (Resemble over its WebSocket can emit frames after the stop);
- abort the active turn on the existing sidecar brain (``session.abort``).

The controller keeps one generation (epoch) per spoken turn. A barge-in
invalidates the epoch, clears the pending-chunk queue and invokes the stop
callback synchronously *before* awaiting the sidecar abort, so a slow abort
cannot delay silence. The async abort is dispatched by the event handler and
may settle afterwards.

The LiveKit package is not imported here; ``GatedTts`` wraps any TTS object
whose ``synthesize`` returns an async iterator, and ``install_barge_in`` wires
the session's ``user_state_changed`` event.
"""

from __future__ import annotations

import asyncio
import inspect
from collections import deque
from typing import Any, Callable, Deque, Iterable

#: RFC-0034 §4.3 target: user speech onset -> output silence.
MAX_INTERRUPT_MS = 200.0

#: LiveKit user states that mean the person is speaking to the agent.
_SPEECH_STATES = frozenset({"speaking", "listening"})


class BargeInController:
    """Coordinates playback, TTS chunk gating and the sidecar turn abort."""

    def __init__(
        self,
        *,
        stop_playback: Callable[[], Any] | None = None,
        abort_turn: Callable[[], Any] | None = None,
        clock: Callable[[], float] | None = None,
        max_interrupt_ms: float = MAX_INTERRUPT_MS,
    ) -> None:
        import time

        self.stop_playback = stop_playback
        self.abort_turn = abort_turn
        self._clock = clock or time.monotonic
        self.max_interrupt_ms = float(max_interrupt_ms)
        self._generation = 0
        self._speaking = False
        self._interrupted = False
        self._queue: Deque[Any] = deque()
        self._last_interrupt_ms: float | None = None
        self._interrupt_count = 0
        self._tasks: set[asyncio.Task[Any]] = set()

    @property
    def generation(self) -> int:
        """The current spoken-turn epoch; stale chunks carry an older value."""
        return self._generation

    @property
    def is_speaking(self) -> bool:
        return self._speaking

    @property
    def pending_chunks(self) -> tuple[Any, ...]:
        return tuple(self._queue)

    @property
    def last_interrupt_ms(self) -> float | None:
        return self._last_interrupt_ms

    @property
    def interrupt_count(self) -> int:
        return self._interrupt_count

    def begin_turn(self) -> int:
        """Start one spoken turn; returns the generation to tag its audio."""
        self._generation += 1
        self._interrupted = False
        self._speaking = True
        self._queue.clear()
        return self._generation

    def end_turn(self, generation: int | None = None) -> None:
        """The turn finished (or its TTS stream closed) without a barge-in."""
        if generation is not None and generation != self._generation:
            return
        if not self._interrupted:
            self._speaking = False

    def accept_chunk(self, generation: int) -> bool:
        """True while a TTS chunk of ``generation`` may still be played."""
        return (
            self._speaking
            and not self._interrupted
            and generation == self._generation
        )

    def enqueue_chunk(self, generation: int, chunk: Any) -> bool:
        """Queue one chunk for playback; reject stale post-barge-in chunks."""
        if not self.accept_chunk(generation):
            return False
        self._queue.append(chunk)
        return True

    def pop_chunk(self) -> Any | None:
        """Return the next queued chunk, or None when the queue is empty."""
        if not self._queue:
            return None
        return self._queue.popleft()

    async def on_user_speech(self) -> float | None:
        """Barge in if the assistant is speaking.

        Returns the measured time to stop playback in milliseconds, or ``None``
        when the user spoke while the assistant was not speaking (no barge-in).
        Playback stops and the queue is cleared before the sidecar abort is
        awaited, so silence never waits on the sidecar round-trip.
        """
        if not self._speaking:
            return None
        started = self._clock()
        self._speaking = False
        self._interrupted = True
        # Invalidate the current epoch: every late chunk from the interrupted
        # TTS stream fails `accept_chunk` and is discarded.
        self._generation += 1
        self._queue.clear()
        stop_error: BaseException | None = None
        stop = self.stop_playback
        if stop is not None:
            try:
                result = stop()
                if inspect.isawaitable(result):
                    await result
            except BaseException as exc:  # still abort the turn, then surface it
                stop_error = exc
        elapsed_ms = (self._clock() - started) * 1000.0
        self._last_interrupt_ms = elapsed_ms
        self._interrupt_count += 1
        abort = self.abort_turn
        if abort is not None:
            result = abort()
            if inspect.isawaitable(result):
                await result
        if stop_error is not None:
            raise stop_error
        return elapsed_ms


class GatedAudioStream:
    """Async iterator over TTS audio that drops chunks after a barge-in."""

    def __init__(
        self, stream: Any, generation: int, controller: BargeInController
    ) -> None:
        self._stream = stream
        self._generation = generation
        self._controller = controller
        self._iterator = stream.__aiter__() if hasattr(stream, "__aiter__") else stream
        self._closed = False

    def __aiter__(self) -> "GatedAudioStream":
        return self

    async def __anext__(self) -> Any:
        if self._closed:
            raise StopAsyncIteration
        while True:
            if not self._controller.accept_chunk(self._generation):
                await self._close()
                raise StopAsyncIteration
            try:
                item = await self._iterator.__anext__()
            except StopAsyncIteration:
                self._controller.end_turn(self._generation)
                self._closed = True
                raise
            if not self._controller.accept_chunk(self._generation):
                await self._close()
                raise StopAsyncIteration
            return item

    async def _close(self) -> None:
        if self._closed:
            return
        self._closed = True
        closer = getattr(self._stream, "aclose", None)
        if callable(closer):
            try:
                result = closer()
                if inspect.isawaitable(result):
                    await result
            except Exception:
                pass

    async def __aenter__(self) -> "GatedAudioStream":
        enter = getattr(self._stream, "__aenter__", None)
        if callable(enter):
            result = enter()
            if inspect.isawaitable(result):
                await result
        return self

    async def __aexit__(self, *_exc: Any) -> None:
        await self._close()

    def __getattr__(self, name: str) -> Any:
        return getattr(self._stream, name)


class GatedTts:
    """Wrap a LiveKit TTS so each synthesized turn is gated by barge-in."""

    def __init__(self, inner: Any, controller: BargeInController) -> None:
        self._inner = inner
        self._controller = controller

    def synthesize(self, text: str, *args: Any, **kwargs: Any) -> GatedAudioStream:
        generation = self._controller.begin_turn()
        stream = self._inner.synthesize(text, *args, **kwargs)
        return GatedAudioStream(stream, generation, self._controller)

    def __getattr__(self, name: str) -> Any:
        return getattr(self._inner, name)


def _event_state(event: Any) -> str:
    if isinstance(event, dict):
        value = event.get("new_state") or event.get("state")
    else:
        value = getattr(event, "new_state", None) or getattr(event, "state", None)
    if value is None:
        value = event if isinstance(event, str) else ""
    value = getattr(value, "value", value)
    return str(value or "").lower()


def install_barge_in(session: Any, controller: BargeInController) -> BargeInController:
    """Wire a LiveKit AgentSession's user speech to the barge-in controller."""
    interrupt = getattr(session, "interrupt", None)
    if callable(interrupt) and controller.stop_playback is None:
        controller.stop_playback = interrupt

    register = getattr(session, "on", None)
    if not callable(register):
        return controller

    def on_user_state_changed(event: Any) -> None:
        if _event_state(event) not in _SPEECH_STATES:
            return
        if not controller.is_speaking:
            return
        try:
            running = asyncio.get_running_loop()
        except RuntimeError:
            return
        task = running.create_task(controller.on_user_speech())
        controller._tasks.add(task)
        task.add_done_callback(controller._tasks.discard)

    register("user_state_changed", on_user_state_changed)
    return controller
