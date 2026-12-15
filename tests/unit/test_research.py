"""Research job tests: the sidecar's second, larger tool budget.

PRD ``docs/prd/research-assistant.md``. An ask answers beside the user's work
in three tool steps (RFC-0007:51); a research job runs for a minute, plans,
searches and fetches, so it needs a budget of its own instead of a raised
ceiling for every keystroke. These are the contract tests for that job, one
requirement at a time.

R2 — the job's budget is its own: twelve steps by default, reported as they run,
while the ask keeps its three.
R3 — the job writes its plan before it looks anything up.
R4 — the fetcher reads an http(s) page from a public host, and at most one page of
bytes from it.
R5 — every finding in the brief cites a page the job actually fetched, and one that
cannot is dropped instead of printed uncited.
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

from app.infrastructure.tools.web import (
    WEB_FETCH_MAX_BYTES,
    WebFetchTool,
    _fetch,
    _public_addresses,
    _read_capped,
    read_page_header,
)
from app.interfaces.sidecar.research import (
    ResearchJob,
    run_research_job,
    save_brief,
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


# ---------------------------------------------------------------------------
# R4 — the fetcher reads an http(s) page from a public host, and no more
# ---------------------------------------------------------------------------


class _FakeBody:
    """A response body the fetcher has to cap, without a network in the test."""

    def __init__(self, blob: bytes) -> None:
        self._blob = blob

    async def iter_chunked(self, size: int):
        for start in range(0, len(self._blob), size):
            yield self._blob[start : start + size]


class _FakeResponse:
    """One scripted hop: a status, its headers, and a body."""

    def __init__(
        self,
        status: int,
        headers: dict[str, str] | None = None,
        body: bytes = b"",
        charset: str = "utf-8",
    ) -> None:
        self.status = status
        self.headers = headers or {}
        self.content = _FakeBody(body)
        self.charset = charset

    async def __aenter__(self) -> "_FakeResponse":
        return self

    async def __aexit__(self, *exc: object) -> None:
        return None


class _FakeSession:
    """The hops a job is allowed to request, and the ones it actually asked for."""

    def __init__(self, hops: dict[str, _FakeResponse]) -> None:
        self._hops = hops
        self.requested: list[str] = []

    def get(self, url: str, **kwargs: object) -> _FakeResponse:
        self.requested.append(url)
        return self._hops.get(url, _FakeResponse(599))


def _test_resolver(host: str, port: int | None = None) -> list[str]:
    """Resolve the test's public host, and every other host for real."""
    if host == "public.test":
        return ["93.184.216.34"]
    return _public_addresses(host, port)


def test_fetch_refuses_non_http_and_private_hosts() -> None:
    """R4: a source is an http(s) page on a public host — nothing else is read.

    A research job follows whatever the model and the pages tell it to, so the
    fetcher is the boundary: `file:` reads the disk it runs on, and a loopback,
    link-local or private address is the machine itself (``169.254.169.254`` is
    the cloud metadata service), not a source. A redirect is a URL the page
    chose, so every hop is checked, not only the first.
    """
    tool = WebFetchTool()

    for url in (
        "file:///etc/passwd",
        "javascript:alert(document.cookie)",
        "ftp://example.com/paper.pdf",
    ):
        answer = asyncio.run(tool.execute(url))
        assert answer.startswith("Error:"), f"{url} must be refused, saw {answer}"

    for url in (
        "http://127.0.0.1:8080/admin",
        "http://localhost:11434/api/generate",
        "http://169.254.169.254/latest/meta-data/",
        "http://10.1.2.3/internal",
        "http://192.168.0.5/router",
        "http://[::1]:8080/",
    ):
        answer = asyncio.run(tool.execute(url))
        assert answer.startswith("Error:"), f"{url} must be refused, saw {answer}"
        assert "public" in answer, f"the refusal must say why, saw {answer}"

    # A public page that redirects the job at a private address is refused at the
    # hop, and the private host is never requested.
    session = _FakeSession(
        {
            "http://public.test/article": _FakeResponse(
                302, {"Location": "http://169.254.169.254/latest/meta-data/"}
            ),
        }
    )
    answer = asyncio.run(
        _fetch(
            session,  # type: ignore[arg-type]
            "http://public.test/article",
            headers={},
            timeout=None,
            resolve=_test_resolver,
        )
    )
    assert answer.startswith("Error:"), f"the redirect must be refused, saw {answer}"
    assert "public" in answer, f"the refusal must say why, saw {answer}"
    assert session.requested == ["http://public.test/article"], (
        f"only the public hop may be requested, saw {session.requested}"
    )


def test_fetch_caps_the_bytes_it_reads_per_source() -> None:
    """R4: one source spends one page of bytes, not the job's whole window."""
    blob = b"x" * (WEB_FETCH_MAX_BYTES + 5_000)
    text, truncated = asyncio.run(
        _read_capped(SimpleNamespace(content=_FakeBody(blob), charset="utf-8"))
    )

    assert truncated is True, "a body over the cap must be reported as truncated"
    assert len(text.encode()) == WEB_FETCH_MAX_BYTES, (
        f"the fetcher reads exactly {WEB_FETCH_MAX_BYTES} bytes, saw {len(text)}"
    )

    small, cut = asyncio.run(
        _read_capped(SimpleNamespace(content=_FakeBody(b"a page"), charset="utf-8"))
    )
    assert (small, cut) == ("a page", False), "a body under the cap is read whole"


# ---------------------------------------------------------------------------
# R5 — a finding that cannot be tied to a page the job read is not a finding
# ---------------------------------------------------------------------------


class _PagesRegistry:
    """A registry whose ``web_fetch`` answers with the page it would have read.

    A search result is a URL the job *saw*; a fetched page is one it *read*. The
    difference is the whole requirement, so the fake answers them differently:
    the search lists two URLs and the fetch reads one.
    """

    def __init__(self) -> None:
        self.executed: list[tuple[str, dict]] = []

    def get_definitions(self) -> list[dict]:
        return []

    async def execute(self, name: str, arguments: dict) -> str:
        self.executed.append((name, dict(arguments)))
        if name == "web_search":
            return (
                "1. Annual report\n   URL: https://example.org/report\n   numbers\n"
                "2. Blog post\n   URL: https://example.org/blog\n   a rumour\n"
            )
        url = str(arguments.get("url", ""))
        if url.rstrip("/#") == "https://example.org/report":
            return (
                "Title: Annual report\n\nURL: https://example.org/report\n\n"
                "Adoption grew 40% this year."
            )
        return f"Error: HTTP 599 when fetching {url}"


class _FetchesThenBriefs:
    """A scripted model: a plan, one fetch, then the brief it wants to print."""

    def __init__(self, plan: str, fetch_url: str, brief: str) -> None:
        self.calls: list[dict] = []
        self._plan = plan
        self._fetch_url = fetch_url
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
        if index == 1:
            return {
                "response": "",
                "tool_calls": [
                    _ToolCall("c1", "web_fetch", {"url": self._fetch_url})
                ],
                "reasoning_content": None,
            }
        return {
            "response": self._brief,
            "tool_calls": [],
            "reasoning_content": None,
        }


def _run_job(client: object, registry: object) -> str:
    brief, _tools = asyncio.run(
        run_research_job(
            job=ResearchJob(question="how did adoption change this year"),
            llm_client=client,
            tool_registry=registry,
            messages=[{"role": "user", "content": "how did adoption change this year"}],
        )
    )
    assert brief is not None, "a job that was not aborted returns a brief"
    return brief


def test_every_finding_cites_a_fetched_url() -> None:
    """R5: the brief may only cite a page the job actually fetched.

    The model is scripted to print three findings and two sources: the page it
    fetched, a page it only saw in a result list, and one it invented with no
    source at all. Only a fetched page is a source, so the two uncited findings
    are dropped rather than printed, and the Sources list is rebuilt from what
    survived — a brief with no provenance is exactly what this product refuses
    to ship.
    """
    brief = (
        "## Summary\n"
        "Adoption grew, and the programme was reorganised.\n\n"
        "## Findings\n"
        "- Adoption grew 40% this year — [Annual report](https://example.org/report)\n"
        "- The board was replaced in 2019 — [Blog post](https://example.org/blog)\n"
        "- It is the largest programme in the country — no source given\n\n"
        "## Sources\n"
        "- [Annual report](https://example.org/report)\n"
        "- [Blog post](https://example.org/blog)\n"
    )
    client = _FetchesThenBriefs(
        plan=json.dumps({"sub_questions": ["How did adoption change?"]}),
        fetch_url="https://example.org/report",
        brief=brief,
    )
    registry = _PagesRegistry()

    answer = _run_job(client, registry)

    assert "Adoption grew 40% this year" in answer, (
        f"a finding with a fetched source survives, saw {answer!r}"
    )
    assert "The board was replaced in 2019" not in answer, (
        f"a page only seen in a search is not a source, saw {answer!r}"
    )
    assert "It is the largest programme in the country" not in answer, (
        f"a fact with no source is dropped, not printed uncited, saw {answer!r}"
    )
    assert "example.org/blog" not in answer, (
        f"a URL the job never fetched must not reach the brief, saw {answer!r}"
    )
    sources = answer.split("## Sources", 1)[1]
    assert "https://example.org/report" in sources, (
        f"the Sources list names the page that was read, saw {sources!r}"
    )


def test_a_brief_with_nothing_sourced_says_so() -> None:
    """R5: when no finding survives, the brief says that instead of printing one.

    Dropping every finding silently would leave a summary asserting facts with
    no source, which is the same defect with fewer words.
    """
    brief = (
        "## Summary\n"
        "Everything changed.\n\n"
        "## Findings\n"
        "- A fact from a page nobody read — [Blog](https://example.org/blog)\n"
        "- Another fact with no citation at all\n"
    )
    client = _FetchesThenBriefs(
        plan=json.dumps({"sub_questions": ["What changed?"]}),
        fetch_url="https://example.org/report",
        brief=brief,
    )

    answer = _run_job(client, _PagesRegistry())

    assert "Everything changed." not in answer, (
        f"a summary of dropped findings must not be printed as a brief, saw {answer!r}"
    )
    assert "A fact from a page nobody read" not in answer, f"saw {answer!r}"
    assert "sourced" in answer.lower() or "source" in answer.lower(), (
        f"the brief must say nothing could be sourced, saw {answer!r}"
    )


# ---------------------------------------------------------------------------
# R7 — a finished brief is kept: in memory with its sources, and in the vault
# ---------------------------------------------------------------------------


def test_brief_is_saved_with_its_sources(tmp_path: Path) -> None:
    """R7: the brief lands in memory with its sources as provenance, and — when a
    vault is configured — as one markdown file that never replaces a note.

    Two saves of the same question are two notes: the second may not overwrite
    the first, so the file it writes has a name of its own and the first is left
    exactly as it was.
    """
    vault = tmp_path / "vault"
    vault.mkdir()
    question = "How did adoption change this year?"
    brief = (
        "## Summary\n"
        "Adoption grew.\n\n"
        "## Findings\n"
        "- Adoption grew 40% this year — [Annual report](https://example.org/report)\n\n"
        "## Sources\n"
        "- https://example.org/report\n"
    )
    saved: list[dict] = []

    async def memory(entry: dict) -> dict:
        saved.append(dict(entry))
        return {"id": "mem_research_1", "created": True}

    first = asyncio.run(
        save_brief(question=question, brief=brief, memory=memory, vault=vault)
    )

    assert saved, "a finished brief is written to memory, not only streamed"
    assert saved[0]["source_refs"] == ["https://example.org/report"], (
        f"the pages the job read are the note's provenance, saw {saved[0]!r}"
    )
    assert "Adoption grew 40% this year" in str(saved[0]["body"]), (
        f"memory keeps the brief itself, saw {saved[0]!r}"
    )
    assert first.memory_id == "mem_research_1"
    assert first.note, "a configured vault gets a markdown note"
    first_note = Path(first.note)
    assert first_note.exists(), f"the note exists at {first_note}"
    first_text = first_note.read_text(encoding="utf-8")
    assert "Adoption grew 40% this year" in first_text
    assert "https://example.org/report" in first_text, (
        f"the note keeps its sources, saw {first_text!r}"
    )

    second = asyncio.run(
        save_brief(
            question=question,
            brief=brief.replace("40%", "41%"),
            memory=memory,
            vault=vault,
        )
    )

    assert second.note, "a second brief is saved too"
    assert Path(second.note) != first_note, (
        f"a second note must not take the first one's name, saw {second.note}"
    )
    assert first_note.read_text(encoding="utf-8") == first_text, (
        "an existing note is never overwritten"
    )


def test_brief_is_saved_without_a_vault(tmp_path: Path) -> None:
    """R7: no vault configured means memory only — nothing is written outside it."""
    saved: list[dict] = []

    async def memory(entry: dict) -> dict:
        saved.append(dict(entry))
        return {"id": "mem_research_2", "created": True}

    record = asyncio.run(
        save_brief(
            question="What changed?",
            brief=(
                "## Findings\n- It changed — [Report](https://example.org/r)\n"
                "\n## Sources\n- https://example.org/r\n"
            ),
            memory=memory,
            vault=None,
        )
    )

    assert saved, "memory is the destination when no vault is configured"
    assert record.memory_id == "mem_research_2"
    assert record.note is None, f"no vault, no note, saw {record.note!r}"
    assert not any(tmp_path.iterdir()), "nothing is written outside the vault"


def test_a_finished_job_files_its_brief_through_the_sidecar(
    tmp_path: Path, monkeypatch
) -> None:
    """R7: the job's own save path — the env vault path and the memory write.

    `_keep_brief` is what a finished `research.start` calls: the vault path the
    shell injected at spawn, and `memory.save` upstream. A failure on either
    side is reported and never eats the brief, so the record it answers is what
    is asserted here rather than an exception.
    """
    import io

    from app.interfaces.sidecar.server import SidecarServer

    server = SidecarServer(io.StringIO(), io.StringIO())
    written: list[dict] = []

    async def memory(entry: dict) -> dict:
        written.append(dict(entry))
        return {"id": "mem_research_3", "created": True}

    server._memory_save = memory  # type: ignore[method-assign]
    monkeypatch.setenv("RUOXI_VAULT_PATH", str(tmp_path))

    record = asyncio.run(
        server._keep_brief(
            "What changed?",
            "## Findings\n- It changed — [Report](https://example.org/r)\n",
        )
    )

    assert written, "the brief reaches memory through the sidecar's own path"
    assert record["memory_id"] == "mem_research_3"
    assert record["note"], "the injected vault path is where the note lands"
    assert Path(str(record["note"])).exists()
    assert Path(str(record["note"])).parent == tmp_path / "research"


def test_a_read_page_is_recognised_by_the_header_the_fetcher_writes() -> None:
    """R5: `FetchedPages` and `web_fetch`'s header are pinned together.

    The citation check finds the fetched URL in the header `_fetch` writes. That
    header used to be matched against a copy of itself written into this file, so
    a formatting change in `web.py` passed every test while production dropped
    every finding as unsourced. The header here is the fetcher's own.
    """
    from app.interfaces.sidecar.research import FetchedPages

    pages = FetchedPages()
    pages.record(
        "web_fetch",
        read_page_header("Annual report", "https://example.org/report")
        + "Adoption grew 40% this year.",
    )

    assert pages.has("https://example.org/report"), (
        "a page read through web_fetch is a source, saw " f"{pages.urls()!r}"
    )
    assert pages.urls() == ["https://example.org/report"], (
        f"one page is one source, saw {pages.urls()!r}"
    )


def test_a_title_with_a_newline_is_still_one_header_line() -> None:
    """R5: a page title cannot push its own URL past the reader.

    The reader matches the header line by line, so a `<title>` that carries a
    newline put the URL line where the regex no longer looked and the page was
    dropped as a source after it had been read. The one place that writes the
    header flattens the title into a single line.
    """
    from app.interfaces.sidecar.research import FetchedPages

    header = read_page_header("Annual\nreport", "https://example.org/report")
    assert header == "Title: Annual report\n\nURL: https://example.org/report\n\n", (
        f"the title is one line, saw {header!r}"
    )

    pages = FetchedPages()
    pages.record("web_fetch", header + "Adoption grew 40% this year.")
    assert pages.has("https://example.org/report"), (
        "a title with a newline must not hide the page's URL, saw "
        f"{pages.urls()!r}"
    )


def test_a_blank_question_is_refused_and_leaves_the_sidecar_idle(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    """A whitespace-only question is refused instead of wedging the sidecar.

    `min_length=1` let `"   "` through, the job raised in its `__post_init__`
    before the handler's `try`, and the request was never answered while `_busy`
    stayed set: every later `research.start` was refused as BUSY until restart.
    The protocol boundary refuses it, answers the request id and stays idle.
    """
    import io

    from app.interfaces.sidecar.envelopes import ErrorCode, RpcRequest
    from app.interfaces.sidecar.server import SidecarServer

    monkeypatch.setenv("RUOXI_WORKSPACE", str(tmp_path))
    monkeypatch.setenv("RUOXI_OFFLINE", "1")
    out = io.StringIO()
    server = SidecarServer(io.StringIO(), out)

    async def scenario() -> None:
        await server._dispatch(
            RpcRequest(
                jsonrpc="2.0",
                id=7,
                method="research.start",
                params={"question": "   \n\t "},
            )
        )
        if server._ask_task is not None:
            await asyncio.gather(server._ask_task, return_exceptions=True)

    asyncio.run(scenario())

    replies = [json.loads(line) for line in out.getvalue().splitlines() if line]
    assert replies, "a refused job still answers the request it was given"
    assert replies[-1]["id"] == 7, f"the reply names the request, saw {replies[-1]!r}"
    assert replies[-1]["error"]["code"] == int(ErrorCode.INVALID_PARAMS), (
        f"a blank question is bad params, saw {replies[-1]!r}"
    )
    assert server._busy is False, (
        "a refused job must not leave the sidecar busy for every later job"
    )


def test_a_job_that_cannot_be_built_still_answers_and_goes_idle(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    """R2: the job is built inside the answered window, not before it.

    The envelope refuses a blank question before a job exists, so nothing at
    this head reaches `ResearchJob.__post_init__` — which is exactly why the
    try-move needs its own pin. Any other constructor failure must still answer
    the request id and clear `_busy`, or the sidecar is wedged until restart.
    The raise is injected, because no real question can cause one.
    """
    import io

    import app.interfaces.sidecar.server as server_module
    from app.interfaces.sidecar.envelopes import ErrorCode, RpcRequest
    from app.interfaces.sidecar.server import SidecarServer

    class RefusesItsQuestion:
        def __init__(self, question: str) -> None:
            raise ValueError("this job refuses its own question")

    monkeypatch.setenv("RUOXI_WORKSPACE", str(tmp_path))
    monkeypatch.setenv("RUOXI_OFFLINE", "1")
    monkeypatch.setattr(server_module, "ResearchJob", RefusesItsQuestion)
    out = io.StringIO()
    server = SidecarServer(io.StringIO(), out)

    async def scenario() -> None:
        await server._dispatch(
            RpcRequest(
                jsonrpc="2.0",
                id=9,
                method="research.start",
                params={"question": "what changed in the bond market this week?"},
            )
        )
        if server._ask_task is not None:
            await asyncio.gather(server._ask_task, return_exceptions=True)

    asyncio.run(scenario())

    replies = [json.loads(line) for line in out.getvalue().splitlines() if line]
    assert replies, "a job that cannot be built still answers its request"
    assert replies[-1]["id"] == 9, f"the reply names the request, saw {replies[-1]!r}"
    assert replies[-1]["error"]["code"] == int(ErrorCode.INTERNAL), (
        f"a constructor failure is an internal error, saw {replies[-1]!r}"
    )
    assert server._busy is False, (
        "a job that never started must not leave the sidecar busy"
    )
