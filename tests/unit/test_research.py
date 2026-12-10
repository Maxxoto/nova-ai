"""Research job tests: the sidecar's second, larger tool budget.

PRD ``docs/prd/research-assistant.md``. An ask answers beside the user's work
in three tool steps (RFC-0007:51); a research job runs for a minute, plans,
searches and fetches, so it needs a budget of its own instead of a raised
ceiling for every keystroke. These are the contract tests for that job, one
requirement at a time.

R2 — the job's budget is its own: twelve steps by default, reported as they run,
while the ask keeps its three.
"""

from __future__ import annotations

import asyncio
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path
from types import SimpleNamespace

from app.interfaces.sidecar.research import (
    ResearchJob,
    run_research_job,
)

REPO_ROOT = Path(__file__).resolve().parents[2]

# The sidecar reads and writes the panel thread under ``RUOXI_WORKSPACE``; a
# test process owns its own directory so it never grows the user's ``~/.nova``.
WORKSPACE = Path(tempfile.mkdtemp(prefix="nova-research-test-"))

ENV = {
    **os.environ,
    "PYTHONPATH": str(REPO_ROOT / "src"),
    "RUOXI_UPSTREAM_TIMEOUT_S": "0.5",
    "RUOXI_WORKSPACE": str(WORKSPACE),
}


class SidecarProcess:
    """The real sidecar over stdio, scripted so no call leaves the process."""

    def __init__(self, env_overrides: dict[str, str]) -> None:
        env = {**ENV, **env_overrides}
        self.proc = subprocess.Popen(
            [sys.executable, "-m", "app.interfaces.sidecar"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            env=env,
            cwd=REPO_ROOT,
        )

    def send(self, payload: dict[str, object]) -> None:
        assert self.proc.stdin is not None
        self.proc.stdin.write(json.dumps(payload) + "\n")
        self.proc.stdin.flush()

    def read_msg(self) -> dict[str, object]:
        assert self.proc.stdout is not None
        line = self.proc.stdout.readline()
        assert line, "sidecar closed stdout unexpectedly"
        return json.loads(line)

    def close(self) -> None:
        if self.proc.stdin is not None:
            self.proc.stdin.close()
        self.proc.wait(timeout=10)


def _script_file(path: Path, items: list[dict]) -> str:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(items), encoding="utf-8")
    return str(path)


def _scripted(script: str) -> dict[str, str]:
    """The env that makes the sidecar answer from a script instead of a network."""
    return {
        "RUOXI_LLM_MOCK": "",
        "RUOXI_LLM_SCRIPT": script,
        "RUOXI_LLM_BASE_URL": "http://127.0.0.1:9",
        "RUOXI_LLM_API_KEY": "sk-test",
        "RUOXI_OFFLINE": "",
    }


def _tool_round(call_id: str) -> dict:
    """One turn that asks for a lookup instead of answering."""
    return {
        "content": "",
        "tool_calls": [
            {
                "id": call_id,
                "name": "memory_search",
                "arguments": json.dumps({"query": "krebs"}),
            }
        ],
    }


def _run_rounds(
    sidecar: SidecarProcess, request_id: int, method: str, params: dict
) -> tuple[dict, list[dict]]:
    """Send one request, answer its upstream calls, and collect its tool steps.

    The scripted model asks for a tool every turn, so the only thing that ends
    either loop is its own budget — which is exactly what R2 measures.
    """
    sidecar.send(
        {
            "jsonrpc": "2.0",
            "id": request_id,
            "method": method,
            "params": params,
        }
    )
    steps: list[dict] = []
    final: dict | None = None
    for _ in range(600):
        msg = sidecar.read_msg()
        if msg.get("method") == "memory.search":
            sidecar.send({"jsonrpc": "2.0", "id": msg["id"], "result": []})
        elif msg.get("method") == "memory.digest":
            sidecar.send(
                {"jsonrpc": "2.0", "id": msg["id"], "result": {"digest": ""}}
            )
        elif msg.get("method") == "agent.tool_step":
            steps.append(dict(msg["params"]))
        if msg.get("id") == request_id:
            final = msg
            break
    assert final is not None, f"{method} never answered"
    return final, steps


def test_research_budget_is_separate_from_the_ask_budget(tmp_path: Path) -> None:
    """R2: the job spends twelve steps, the ask still spends three.

    The same scripted model — one that never stops asking for a tool — drives
    both requests, so the only thing that ends either loop is its own budget. A
    job that inherited the ask's ceiling stops at three; one with a budget of its
    own reaches twelve and says so on every step.
    """
    ask_script = _script_file(
        tmp_path / "ask.json",
        [
            *(_tool_round(f"ask{i}") for i in range(3)),
            {"content": "ask wrapped up", "tool_calls": []},
        ],
    )
    research_script = _script_file(
        tmp_path / "research.json",
        [
            # R3: the job writes its plan before the loop starts, so the first
            # model call is the plan and never a search.
            {"content": json.dumps({"sub_questions": ["what changed"]}), "tool_calls": []},
            *(_tool_round(f"research{i}") for i in range(12)),
            {"content": "research brief", "tool_calls": []},
        ],
    )
    ask = SidecarProcess(_scripted(ask_script))
    try:
        ask.send({"jsonrpc": "2.0", "id": 1, "method": "ping"})
        assert ask.read_msg().get("id") == 1
        ask_final, ask_steps = _run_rounds(
            ask,
            2,
            "session.ask",
            {"transcript": "keep searching", "capture_ids": []},
        )
        assert [s["of"] for s in ask_steps] == [3, 3, 3], (
            f"an ask keeps its three-step ceiling, saw {ask_steps}"
        )
        assert [s["step"] for s in ask_steps] == [1, 2, 3]
        assert ask_final["result"]["answer"] == "ask wrapped up"
    finally:
        ask.close()

    job = SidecarProcess(_scripted(research_script))
    try:
        job.send({"jsonrpc": "2.0", "id": 1, "method": "ping"})
        assert job.read_msg().get("id") == 1
        job_final, job_steps = _run_rounds(
            job,
            3,
            "research.start",
            {"question": "compare X and Y and tell me what changed this year"},
        )
        assert [s["of"] for s in job_steps] == [12] * 12, (
            f"a research job reports its own budget of 12, saw {job_steps}"
        )
        assert [s["step"] for s in job_steps] == list(range(1, 13)), (
            "every step is reported, in order"
        )
        result = job_final["result"]
        assert result["budget"] == 12
        assert result["answer"] == "research brief"
        assert [s["step"] for s in result["steps"]] == list(range(1, 13))
    finally:
        job.close()


# ---------------------------------------------------------------------------
# R3 — the job writes its plan before it searches
# ---------------------------------------------------------------------------


class _ToolCall:
    """The call shape the real clients return (``run_tool_loop`` reads it)."""

    def __init__(self, call_id: str, name: str, arguments: dict) -> None:
        self.id = call_id
        self.function = SimpleNamespace(name=name, arguments=arguments)


class _FakeLLM:
    """A scripted model: one plan call, then tool rounds, then a brief."""

    def __init__(self, plan: str, tool_rounds: int = 1, brief: str = "the brief") -> None:
        self.calls: list[dict] = []
        self._plan = plan
        self._tool_rounds = tool_rounds
        self._brief = brief

    async def chat_completion(
        self,
        messages: list[dict],
        thread_id: str | None = None,
        model: str | None = None,
        streaming: bool | None = False,
        tools: list[dict] | None = None,
    ) -> dict:
        self.calls.append({"messages": [dict(m) for m in messages], "tools": tools})
        index = len(self.calls) - 1
        if index == 0:
            return {"response": self._plan, "tool_calls": [], "reasoning_content": None}
        if index <= self._tool_rounds:
            return {
                "response": "",
                "tool_calls": [
                    _ToolCall(f"c{index}", "web_search", {"query": "krebs"})
                ],
                "reasoning_content": None,
            }
        return {"response": self._brief, "tool_calls": [], "reasoning_content": None}


class _FakeRegistry:
    def __init__(self) -> None:
        self.executed: list[str] = []

    def get_definitions(self) -> list[dict]:
        return []

    async def execute(self, name: str, arguments: dict) -> str:
        self.executed.append(name)
        return "3 results"


def test_plans_sub_questions_before_searching() -> None:
    """R3: the plan is written first, and the brief is asked to answer it in order.

    The model is scripted and the tool registry records what ran, so "before the
    first search" is an ordering the test can see rather than a claim: the plan
    callback fires while nothing has been fetched, the plan call carries no tools
    at all, and the loop's prompt carries the sub-questions numbered in order.
    """
    plan_json = json.dumps(
        {
            "sub_questions": [
                "What is X?",
                "How did Y change this year?",
            ]
        }
    )
    client = _FakeLLM(plan=plan_json, tool_rounds=1, brief="the brief")
    registry = _FakeRegistry()
    events: list[tuple] = []
    searched_at_plan: list[list[str]] = []

    async def on_plan(plan: object) -> None:
        events.append(("plan", plan.sub_questions))  # type: ignore[attr-defined]
        searched_at_plan.append(list(registry.executed))

    async def on_step(step: object) -> None:
        events.append(("step", step.step, step.tool))  # type: ignore[attr-defined]

    brief, tools_used = asyncio.run(
        run_research_job(
            job=ResearchJob(question="compare X and Y and tell me what changed"),
            llm_client=client,
            tool_registry=registry,
            messages=[
                {"role": "system", "content": "You are Ruoxi running a research job."},
                {"role": "user", "content": "compare X and Y and tell me what changed"},
            ],
            on_step=on_step,
            on_plan=on_plan,
        )
    )

    assert events[0] == (
        "plan",
        ("What is X?", "How did Y change this year?"),
    ), f"the plan is written before any step, saw {events}"
    assert searched_at_plan == [[]], "nothing may be searched before the plan is written"
    assert events[1:] == [("step", 1, "web_search")]
    assert client.calls[0]["tools"] is None, "the plan call must not run tools"
    assert registry.executed == ["web_search"]

    prompt = "\n".join(str(m.get("content")) for m in client.calls[1]["messages"])
    assert "1. What is X?" in prompt, "the sub-questions reach the model, numbered"
    assert "2. How did Y change this year?" in prompt
    assert prompt.index("1. What is X?") < prompt.index("2. How did Y change this year?")
    assert brief == "the brief"
    assert tools_used == ["web_search"]


def test_plan_falls_back_to_the_question_when_unparseable() -> None:
    """A plan the model could not produce must not stop the job."""
    client = _FakeLLM(plan="I will look into it.", tool_rounds=0, brief="the brief")
    plans: list[tuple] = []

    async def on_plan(plan: object) -> None:
        plans.append(plan.sub_questions)  # type: ignore[attr-defined]

    brief, _ = asyncio.run(
        run_research_job(
            job=ResearchJob(question="what changed in X this year"),
            llm_client=client,
            tool_registry=_FakeRegistry(),
            messages=[{"role": "user", "content": "what changed in X this year"}],
            on_plan=on_plan,
        )
    )

    assert plans == [("what changed in X this year",)], "the question is the plan of last resort"
    assert brief == "the brief"
