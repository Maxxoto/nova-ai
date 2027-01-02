#!/usr/bin/env python3
"""Existing-brain bridge for Ruoxi live conversation (R4, RFC-0034 §4.2).

The live agent must not grow a second brain. This module exposes Ruoxi's
existing sidecar as a LiveKit Agents ``LLM`` adapter: every spoken turn becomes
one ``session.ask`` over the sidecar's stdio JSON-RPC protocol, so the sidecar
keeps owning tools, memory, capture context, the citation guard and the
multi-turn conversation thread. The bridge only streams the sidecar's
``agent.token`` notifications into LiveKit chunks and routes the sidecar's
upstream requests (memory/capture calls) to a caller-supplied router.

The LiveKit package is imported lazily so the repository gate can exercise the
adapter with a stub module and without installing the agent extras.
"""

from __future__ import annotations

import asyncio
import inspect
import json
import os
import shlex
import subprocess
import sys
import threading
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, AsyncIterator, Callable, Mapping, Sequence

REPO_ROOT = Path(__file__).resolve().parents[1]
DEFAULT_TIMEOUT = 120.0


class BrainBridgeError(RuntimeError):
    """The sidecar brain could not be reached or refused the turn."""

    def __init__(self, message: str, *, code: int | None = None) -> None:
        super().__init__(message)
        self.code = code


def default_sidecar_command() -> list[str]:
    """Resolve the sidecar brain command.

    ``RUOXI_LIVE_BRAIN_SIDECAR`` wins (packaged installs and tests point it at
    a wrapper). Otherwise run the repository's existing sidecar module.
    """
    configured = os.environ.get("RUOXI_LIVE_BRAIN_SIDECAR", "").strip()
    if configured:
        return shlex.split(configured)
    return [sys.executable, "-m", "app.interfaces.sidecar"]


def _default_router(method: str, params: Mapping[str, Any]) -> Any:
    """Answer the sidecar's upstream calls with empty local data.

    A live worker that has no shell router yet can still answer text turns; a
    caller that can serve memory/capture methods passes its own router.
    """
    if method == "memory.digest":
        return {"digest": ""}
    if method in {"memory.search", "memory.lookup", "timeline.query"}:
        return []
    if method == "capture.lookup":
        return None
    raise BrainBridgeError(f"no upstream router for {method}")


@dataclass(frozen=True)
class BrainToken:
    """One streamed token from the sidecar's ``agent.token`` notification."""

    answer_id: str
    delta: str


@dataclass(frozen=True)
class BrainToolStep:
    """One sidecar tool step, surfaced for UI/debug logging."""

    answer_id: str
    step: int
    total: int
    tool: str


@dataclass(frozen=True)
class BrainReply:
    """The settled answer of one sidecar ``session.ask``."""

    answer_id: str
    answer: str
    tokens: list[str] = field(default_factory=list)
    tools: list[BrainToolStep] = field(default_factory=list)


BrainEvent = BrainToken | BrainToolStep | BrainReply


class SidecarBrainClient:
    """One persistent sidecar process shared across a live session's turns.

    Reusing one process (and one workspace session file) is what keeps the
    sidecar's episodic thread across live turns. The client speaks the same
    JSON-RPC wire as the Tauri shell: ``session.ask`` / ``session.abort`` out,
    ``agent.token`` / ``agent.tool_step`` / upstream requests back.
    """

    def __init__(
        self,
        *,
        command: Sequence[str] | None = None,
        env: Mapping[str, str] | None = None,
        cwd: str | Path | None = None,
        router: Callable[[str, dict[str, Any]], Any] | Mapping[str, Callable[[dict[str, Any]], Any]] | None = None,
        timeout: float = DEFAULT_TIMEOUT,
    ) -> None:
        self._command = list(command) if command is not None else None
        self._env = dict(env) if env is not None else None
        self._cwd = str(cwd or REPO_ROOT)
        self._router = router
        self._timeout = float(timeout)
        self._proc: subprocess.Popen[str] | None = None
        self._reader: threading.Thread | None = None
        self._stderr_reader: threading.Thread | None = None
        self._write_lock = threading.Lock()
        self._loop: asyncio.AbstractEventLoop | None = None
        self._next_id = 1
        self._pending: dict[int, asyncio.Queue[dict[str, Any]]] = {}
        self._ask_lock = asyncio.Lock()
        self._active_ask_id: int | None = None
        self._closed = False

    def _resolved_command(self) -> list[str]:
        return list(self._command) if self._command is not None else default_sidecar_command()

    def _resolved_env(self) -> dict[str, str]:
        env = dict(os.environ) if self._env is None else dict(self._env)
        src = str(REPO_ROOT / "src")
        parts = [part for part in env.get("PYTHONPATH", "").split(os.pathsep) if part]
        if src not in parts:
            env["PYTHONPATH"] = os.pathsep.join([src, *parts]) if parts else src
        return env

    def start(self) -> None:
        """Spawn the sidecar once; later turns reuse this process."""
        if self._proc is not None and self._proc.poll() is None:
            return
        self._closed = False
        self._proc = subprocess.Popen(
            self._resolved_command(),
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            bufsize=1,
            env=self._resolved_env(),
            cwd=self._cwd,
        )
        self._reader = threading.Thread(target=self._read_stdout, daemon=True)
        self._reader.start()
        self._stderr_reader = threading.Thread(target=self._drain_stderr, daemon=True)
        self._stderr_reader.start()

    def _drain_stderr(self) -> None:
        proc = self._proc
        if proc is None or proc.stderr is None:
            return
        try:
            for _line in proc.stderr:
                pass
        except Exception:
            pass

    def _send_raw(self, payload: dict[str, Any]) -> None:
        proc = self._proc
        if proc is None or proc.stdin is None:
            raise BrainBridgeError("sidecar brain is not running")
        line = json.dumps(payload, separators=(",", ":")) + "\n"
        with self._write_lock:
            try:
                proc.stdin.write(line)
                proc.stdin.flush()
            except (BrokenPipeError, OSError) as exc:
                raise BrainBridgeError(f"sidecar brain connection closed: {exc}") from exc

    async def _route_upstream(self, msg: dict[str, Any]) -> None:
        msg_id = msg.get("id")
        method = str(msg.get("method") or "")
        params = msg.get("params") if isinstance(msg.get("params"), dict) else {}
        try:
            router = self._router
            if router is None:
                result = _default_router(method, params)
            elif isinstance(router, Mapping):
                handler = router.get(method)
                if handler is None:
                    raise BrainBridgeError(f"no upstream router for {method}")
                result = handler(params)
            else:
                result = router(method, params)
            if inspect.isawaitable(result):
                result = await result
            payload: dict[str, Any] = {"jsonrpc": "2.0", "id": msg_id, "result": result}
        except Exception as exc:  # noqa: BLE001 - report refusal upstream
            payload = {
                "jsonrpc": "2.0",
                "id": msg_id,
                "error": {"code": -32601, "message": str(exc)},
            }
        try:
            self._send_raw(payload)
        except BrainBridgeError:
            pass

    def _read_stdout(self) -> None:
        proc = self._proc
        if proc is None or proc.stdout is None:
            return
        try:
            for line in proc.stdout:
                line = line.strip()
                if not line:
                    continue
                try:
                    msg = json.loads(line)
                except (TypeError, ValueError):
                    continue
                if not isinstance(msg, dict):
                    continue
                self._dispatch_inbound(msg)
        except Exception:
            pass
        finally:
            loop = self._loop
            if loop is not None and not loop.is_closed():
                def fail() -> None:
                    for queue in list(self._pending.values()):
                        queue.put_nowait({"__eof__": True})
                try:
                    loop.call_soon_threadsafe(fail)
                except RuntimeError:
                    pass

    def _dispatch_inbound(self, msg: dict[str, Any]) -> None:
        loop = self._loop
        if loop is None or loop.is_closed():
            return
        method = msg.get("method")
        has_id = "id" in msg
        if method and has_id:
            # A sidecar upstream request (memory.search, capture.lookup, ...).
            asyncio.run_coroutine_threadsafe(self._route_upstream(msg), loop)
            return
        if method:
            # A fire-and-forget notification: agent.token / agent.tool_step.
            ask_id = self._active_ask_id
            if ask_id is not None:
                queue = self._pending.get(ask_id)
                if queue is not None:
                    try:
                        loop.call_soon_threadsafe(queue.put_nowait, msg)
                    except RuntimeError:
                        pass
            return
        if has_id:
            try:
                request_id = int(msg["id"])
            except (TypeError, ValueError):
                return
            queue = self._pending.get(request_id)
            if queue is not None:
                try:
                    loop.call_soon_threadsafe(queue.put_nowait, msg)
                except RuntimeError:
                    pass

    def _prepare_loop(self) -> asyncio.AbstractEventLoop:
        loop = asyncio.get_running_loop()
        self._loop = loop
        self.start()
        return loop

    async def _wait_for(self, queue: asyncio.Queue[dict[str, Any]]) -> dict[str, Any]:
        try:
            msg = await asyncio.wait_for(queue.get(), timeout=self._timeout)
        except asyncio.TimeoutError as exc:
            raise BrainBridgeError("sidecar brain timed out waiting for the turn") from exc
        if msg.get("__eof__"):
            raise BrainBridgeError("sidecar brain closed before answering")
        return msg

    async def stream_ask(
        self,
        transcript: str,
        *,
        capture_ids: Sequence[str] = (),
        live_context: Sequence[Mapping[str, Any]] = (),
        answer_length: str = "short",
    ) -> AsyncIterator[BrainEvent]:
        """Ask the sidecar one live turn, streaming tokens as they arrive."""
        if not transcript.strip():
            raise BrainBridgeError("a live turn needs a transcript")
        if self._closed:
            raise BrainBridgeError("sidecar brain is closed")
        self._prepare_loop()
        if self._proc is None:
            raise BrainBridgeError("sidecar brain is not running")
        async with self._ask_lock:
            request_id = self._next_id
            self._next_id += 1
            queue: asyncio.Queue[dict[str, Any]] = asyncio.Queue()
            self._pending[request_id] = queue
            self._active_ask_id = request_id
            params: dict[str, Any] = {
                "transcript": transcript,
                "capture_ids": list(capture_ids),
                "answer_length": answer_length,
            }
            if live_context:
                params["live_context"] = list(live_context)
            tokens: list[str] = []
            tools: list[BrainToolStep] = []
            try:
                self._send_raw(
                    {
                        "jsonrpc": "2.0",
                        "id": request_id,
                        "method": "session.ask",
                        "params": params,
                    }
                )
                while True:
                    msg = await self._wait_for(queue)
                    method = msg.get("method")
                    if method == "agent.token":
                        payload = msg.get("params") if isinstance(msg.get("params"), dict) else {}
                        delta = str(payload.get("delta") or "")
                        answer_id = str(payload.get("answer_id") or "")
                        if delta:
                            tokens.append(delta)
                            yield BrainToken(answer_id=answer_id, delta=delta)
                        continue
                    if method == "agent.tool_step":
                        payload = msg.get("params") if isinstance(msg.get("params"), dict) else {}
                        step = BrainToolStep(
                            answer_id=str(payload.get("answer_id") or ""),
                            step=int(payload.get("step") or 0),
                            total=int(payload.get("of") or 0),
                            tool=str(payload.get("tool") or ""),
                        )
                        tools.append(step)
                        yield step
                        continue
                    if "id" in msg and msg.get("id") == request_id:
                        error = msg.get("error")
                        if isinstance(error, dict):
                            code = error.get("code")
                            raise BrainBridgeError(
                                f"sidecar ask failed: {error.get('message', 'unknown error')}",
                                code=int(code) if isinstance(code, int) else None,
                            )
                        result = msg.get("result") if isinstance(msg.get("result"), dict) else {}
                        answer = str(result.get("answer") or "")
                        answer_id = str(result.get("answer_id") or "")
                        yield BrainReply(
                            answer_id=answer_id,
                            answer=answer,
                            tokens=list(tokens),
                            tools=list(tools),
                        )
                        return
            finally:
                self._pending.pop(request_id, None)
                if self._active_ask_id == request_id:
                    self._active_ask_id = None

    async def ask(
        self,
        transcript: str,
        *,
        capture_ids: Sequence[str] = (),
        live_context: Sequence[Mapping[str, Any]] = (),
        answer_length: str = "short",
    ) -> BrainReply:
        """Run one turn to completion and return its settled reply."""
        reply: BrainReply | None = None
        async for event in self.stream_ask(
            transcript,
            capture_ids=capture_ids,
            live_context=live_context,
            answer_length=answer_length,
        ):
            if isinstance(event, BrainReply):
                reply = event
        if reply is None:
            raise BrainBridgeError("sidecar ask settled without an answer")
        return reply

    async def abort(self) -> None:
        """Abort the active sidecar turn (barge-in, R5)."""
        if self._proc is None or self._proc.poll() is not None:
            return
        loop = self._loop or asyncio.get_running_loop()
        self._loop = loop
        request_id = self._next_id
        self._next_id += 1
        queue: asyncio.Queue[dict[str, Any]] = asyncio.Queue()
        self._pending[request_id] = queue
        try:
            self._send_raw(
                {
                    "jsonrpc": "2.0",
                    "id": request_id,
                    "method": "session.abort",
                    "params": {},
                }
            )
            await self._wait_for(queue)
        finally:
            self._pending.pop(request_id, None)

    def close(self) -> None:
        """Stop the sidecar process and its reader threads."""
        proc = self._proc
        self._proc = None
        self._closed = True
        if proc is None:
            return
        try:
            if proc.stdin is not None:
                proc.stdin.close()
        except Exception:
            pass
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.terminate()
            try:
                proc.wait(timeout=2)
            except subprocess.TimeoutExpired:
                proc.kill()
        for stream in (proc.stdout, proc.stderr):
            try:
                if stream is not None:
                    stream.close()
            except Exception:
                pass

    async def aclose(self) -> None:
        await asyncio.to_thread(self.close)


def _load_llm_module() -> Any:
    try:
        from livekit.agents import llm as livekit_llm  # type: ignore
    except ImportError as exc:  # pragma: no cover - host install dependent
        raise BrainBridgeError(
            "live conversation needs the LiveKit agent packages named in "
            "spikes/livekit-voice/requirements.txt (livekit-agents[resemble])"
        ) from exc
    return livekit_llm


def _message_role(item: Any) -> str:
    if isinstance(item, dict):
        role = item.get("role", "")
    else:
        role = getattr(item, "role", "")
    return str(getattr(role, "value", role) or "").lower()


def _content_text(content: Any) -> str:
    if content is None:
        return ""
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        parts: list[str] = []
        for part in content:
            if isinstance(part, str):
                parts.append(part)
            elif isinstance(part, dict) and part.get("type") == "text":
                parts.append(str(part.get("text") or ""))
            elif hasattr(part, "text"):
                parts.append(str(getattr(part, "text") or ""))
        return "".join(parts)
    return str(content)


def _message_text(item: Any) -> str:
    if isinstance(item, dict):
        if "text_content" in item:
            return _content_text(item.get("text_content"))
        return _content_text(item.get("content"))
    text_content = getattr(item, "text_content", None)
    if text_content is not None:
        if callable(text_content):
            try:
                text_content = text_content()
            except TypeError:
                text_content = None
        if text_content is not None:
            return _content_text(text_content)
    return _content_text(getattr(item, "content", None))


def last_user_text(chat_ctx: Any) -> str:
    """Extract the newest user utterance from a LiveKit ChatContext."""
    if isinstance(chat_ctx, str):
        return chat_ctx.strip()
    items: list[Any]
    if isinstance(chat_ctx, Mapping):
        raw_items = chat_ctx.get("messages") or chat_ctx.get("items") or chat_ctx.get("_items")
        items = list(raw_items or [])
    else:
        items = []
        for attr in ("messages", "items", "_items"):
            value = getattr(chat_ctx, attr, None)
            if callable(value) and not isinstance(value, property):
                try:
                    value = value()
                except TypeError:
                    continue
            if value is not None:
                items = list(value)
                break
        else:
            try:
                items = list(chat_ctx)
            except TypeError:
                items = []
    for item in reversed(items):
        if _message_role(item) != "user":
            continue
        text = _message_text(item).strip()
        if text:
            return text
    return ""


def _make_chunk(llm_mod: Any, answer_id: str, content: str) -> Any:
    # LiveKit 1.9.8 ChatChunk.delta is a ChoiceDelta with string content; older
    # stubs/tests used a ChatMessage-shaped delta, which still works when the
    # module does not expose ChoiceDelta.
    delta_cls = getattr(llm_mod, "ChoiceDelta", None)
    if delta_cls is not None:
        delta = delta_cls(role="assistant", content=content)
    else:
        delta = llm_mod.ChatMessage(role="assistant", content=content)
    chunk_cls = llm_mod.ChatChunk
    try:
        return chunk_cls(id=answer_id or "live", delta=delta)
    except TypeError:
        try:
            return chunk_cls(delta=delta)
        except TypeError:
            return chunk_cls(answer_id or "live", delta)


class _BrainChatStream:
    """Async stream + context manager matching LiveKit 1.9.8's LLMStream use.

    LiveKit's default llm_node enters `async with llm.chat(...) as stream:` and
    iterates chunks. The bridge only needs those two protocols; closing the
    context closes the underlying async generator.
    """

    def __init__(self, iterator: AsyncIterator[Any]) -> None:
        self._iterator = iterator

    def __aiter__(self) -> "_BrainChatStream":
        return self

    async def __anext__(self) -> Any:
        return await self._iterator.__anext__()

    async def aclose(self) -> None:
        closer = getattr(self._iterator, "aclose", None)
        if callable(closer):
            result = closer()
            if inspect.isawaitable(result):
                await result

    async def __aenter__(self) -> "_BrainChatStream":
        return self

    async def __aexit__(self, *_exc: Any) -> None:
        await self.aclose()


def build_live_llm(
    client: SidecarBrainClient,
    *,
    context_provider: Callable[[], Any] | None = None,
    answer_length: str = "short",
    llm_mod: Any | None = None,
) -> Any:
    """Build a LiveKit ``LLM`` adapter backed by the existing sidecar brain.

    ``context_provider`` may return ``capture_ids`` / ``live_context`` (and an
    optional ``answer_length``) for the next turn; those fields travel in the
    sidecar ``session.ask`` so the existing capture context and citation guard
    stay authoritative. Only the newest user utterance is forwarded — the
    sidecar owns the multi-turn thread.
    """
    module = _load_llm_module() if llm_mod is None else llm_mod
    base = module.LLM

    class SidecarLiveLlm(base):  # type: ignore[misc, valid-type]
        def __init__(self) -> None:
            self._client = client
            self._context_provider = context_provider
            self._answer_length = answer_length
            try:
                super().__init__()
            except TypeError:
                pass

        def chat(
            self,
            chat_ctx: Any,
            tools: Any = None,
            conn_options: Any = None,
            **kwargs: Any,
        ) -> _BrainChatStream:
            return _BrainChatStream(self._chat(chat_ctx))

        async def _chat(self, chat_ctx: Any) -> AsyncIterator[Any]:
            transcript = last_user_text(chat_ctx)
            if not transcript:
                return
            context: dict[str, Any] = {}
            if self._context_provider is not None:
                supplied = self._context_provider(transcript)
                if inspect.isawaitable(supplied):
                    supplied = await supplied
                if isinstance(supplied, Mapping):
                    context = dict(supplied)
            capture_ids = tuple(context.get("capture_ids") or ())
            live_context = tuple(context.get("live_context") or ())
            length = str(context.get("answer_length") or self._answer_length)
            emitted = False
            async for event in self._client.stream_ask(
                transcript,
                capture_ids=capture_ids,
                live_context=live_context,
                answer_length=length,
            ):
                if isinstance(event, BrainToken):
                    emitted = True
                    yield _make_chunk(module, event.answer_id, event.delta)
                elif isinstance(event, BrainReply):
                    if not emitted and event.answer:
                        yield _make_chunk(module, event.answer_id, event.answer)

    adapter = SidecarLiveLlm()
    adapter._brain_client = client  # stable handle for tests and debug logs
    return adapter
