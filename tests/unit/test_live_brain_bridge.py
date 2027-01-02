"""R4 of `docs/prd/live-conversation.md`: a live agent turn uses the existing
sidecar brain for tools, memory, capture context and the citation guard, and
keeps multi-turn context across the session.

No LiveKit install and no network: a stub `livekit.agents.llm` module stands in
at the LLM adapter boundary, while the real sidecar brain process runs behind
the shipping stdio bridge with a scripted LLM and a test upstream router.
"""

from __future__ import annotations

import asyncio
import importlib.util
import json
import os
import sys
import types
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
BRAIN_PATH = REPO / "scripts" / "live_brain.py"
SPEC = importlib.util.spec_from_file_location("ruoxi_live_brain", BRAIN_PATH)
assert SPEC is not None and SPEC.loader is not None
live_brain = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = live_brain
SPEC.loader.exec_module(live_brain)


class FakeChatMessage:
    def __init__(self, *, role: str, content: str) -> None:
        self.role = role
        self.content = content

    @property
    def text_content(self) -> str:
        return self.content


class FakeChoiceDelta:
    def __init__(self, *, role: str | None = None, content: str | None = None) -> None:
        self.role = role
        self.content = content


class FakeChatChunk:
    def __init__(self, *, id: str = "", delta: FakeChoiceDelta) -> None:
        self.id = id
        self.delta = delta


class FakeLLM:
    def __init__(self) -> None:
        pass


class FakeChatContext:
    def __init__(self, *texts: str) -> None:
        self.messages = [
            FakeChatMessage(role="user", content=text) for text in texts
        ]


def _fake_llm_module() -> types.ModuleType:
    module = types.ModuleType("livekit.agents.llm")
    module.LLM = FakeLLM
    module.ChatChunk = FakeChatChunk
    module.ChatMessage = FakeChatMessage
    module.ChoiceDelta = FakeChoiceDelta
    return module


def test_live_turn_uses_sidecar_brain_and_keeps_context(tmp_path: Path) -> None:
    script = tmp_path / "script.json"
    script.write_text(
        json.dumps(
            [
                {
                    "content": "",
                    "tool_calls": [
                        {
                            "id": "c1",
                            "name": "memory_search",
                            "arguments": '{"query": "krebs cycle"}',
                        }
                    ],
                },
                {
                    "content": "Krebs happens in the mitochondria [mem_COLD] [mem_FAKE].",
                    "tool_calls": [],
                },
            ]
        ),
        encoding="utf-8",
    )

    # Observe the real sidecar's LLM messages without changing its behavior:
    # the wrapper imports the shipping sidecar and records each call's prompt.
    recorded = tmp_path / "llm-messages.jsonl"
    wrapper = tmp_path / "sidecar_wrapper.py"
    wrapper.write_text(
        "import asyncio, json, os\n"
        "from app.interfaces.sidecar import server as sc\n"
        "orig = sc.ScriptedLLMClient.chat_completion\n"
        "async def recorded(self, messages, *args, **kwargs):\n"
        "    with open(os.environ['RECORD_LLM_MSGS'], 'a', encoding='utf-8') as f:\n"
        "        f.write(json.dumps(messages) + '\\n')\n"
        "    return await orig(self, messages, *args, **kwargs)\n"
        "sc.ScriptedLLMClient.chat_completion = recorded\n"
        "asyncio.run(sc.serve())\n",
        encoding="utf-8",
    )

    seen_upstream: list[tuple[str, dict]] = []

    def router(method: str, params: dict) -> object:
        seen_upstream.append((method, dict(params)))
        if method == "memory.digest":
            return {"digest": ""}
        if method == "memory.search":
            query = str(params.get("query") or "")
            hit = "mem_COLD" if "cycle" in query else "mem_WARM"
            return [
                {
                    "id": hit,
                    "kind": "semantic",
                    "snippet": "krebs",
                    "score": 0.9,
                    "source_refs": [],
                }
            ]
        if method == "capture.lookup":
            return {
                "id": params.get("id"),
                "app": "Safari",
                "window_title": "Krebs cycle notes",
                "abs_path": "",
            }
        if method == "timeline.query":
            return []
        return None

    env = {
        **os.environ,
        "RUOXI_LLM_MOCK": "",
        "RUOXI_LLM_SCRIPT": str(script),
        "RUOXI_LLM_BASE_URL": "http://127.0.0.1:9",
        "RUOXI_LLM_API_KEY": "sk-test",
        "RUOXI_WORKSPACE": str(tmp_path / "workspace"),
        "RUOXI_OFFLINE": "0",
        "RECORD_LLM_MSGS": str(recorded),
    }
    client = live_brain.SidecarBrainClient(
        command=[sys.executable, str(wrapper)],
        env=env,
        cwd=REPO,
        router=router,
    )

    def context(_transcript: str) -> dict:
        return {"capture_ids": ["cap_test"], "live_context": []}

    async def drive():
        llm_mod = _fake_llm_module()
        saved = {
            name: sys.modules.get(name)
            for name in ("livekit", "livekit.agents", "livekit.agents.llm")
        }
        livekit = types.ModuleType("livekit")
        agents = types.ModuleType("livekit.agents")
        agents.llm = llm_mod
        livekit.agents = agents
        sys.modules["livekit"] = livekit
        sys.modules["livekit.agents"] = agents
        sys.modules["livekit.agents.llm"] = llm_mod
        try:
            adapter = live_brain.build_live_llm(
                client, context_provider=context, llm_mod=llm_mod
            )
            first: list[str] = []
            async with adapter.chat(
                FakeChatContext("what do I know about krebs")
            ) as stream:
                async for chunk in stream:
                    first.append(chunk.delta.content)
            second: list[str] = []
            async for chunk in adapter.chat(FakeChatContext("and next?")):
                second.append(chunk.delta.content)
            return "".join(first).strip(), "".join(second).strip()
        finally:
            for name, module in saved.items():
                if module is None:
                    sys.modules.pop(name, None)
                else:
                    sys.modules[name] = module

    try:
        answer_one, answer_two = asyncio.run(drive())
        calls = [
            json.loads(line)
            for line in recorded.read_text(encoding="utf-8").splitlines()
            if line.strip()
        ]
    finally:
        client.close()

    # Tools, memory and the guard are the sidecar's: the tool search ran, the
    # earned citation survived and the invented one was stripped before the
    # stream, and capture context reached the sidecar.
    methods = [method for method, _params in seen_upstream]
    assert "memory.digest" in methods
    assert any(
        method == "memory.search" and params.get("query") == "krebs cycle"
        for method, params in seen_upstream
    ), seen_upstream
    assert any(
        method == "capture.lookup" and params.get("id") == "cap_test"
        for method, params in seen_upstream
    ), seen_upstream
    assert answer_one == "Krebs happens in the mitochondria [mem_COLD]."
    assert "[mem_FAKE]" not in answer_one
    assert answer_two == answer_one

    # Multi-turn context across the same live session: the second turn's
    # sidecar prompt carries the first finished question and answer beside the
    # new utterance. (The scripted client restarts its script per ask, so the
    # proof is the sidecar prompt, not a different canned reply.)
    assert len(calls) == 4, calls
    second_prompt = json.dumps(calls[-1])
    assert "and next?" in second_prompt
    assert "what do I know about krebs" in second_prompt
    assert "Krebs happens in the mitochondria" in second_prompt
