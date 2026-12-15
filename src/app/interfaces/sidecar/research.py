"""The research job: the sidecar's second, larger tool budget.

An ask answers beside the user's work and stops at three tool steps
(``SidecarServer._MAX_TOOL_STEPS``, RFC-0007:51): that is a latency budget for
a panel answer that appears while the user is doing something else. A research
job is a different product surface — it runs for a minute, plans, searches and
fetches — so it declares its own budget instead of raising the ask's ceiling.

The number lives here, once, and is handed to ``run_tool_loop`` by
``run_research_job``: neither path can drift into the other's ceiling, and the
step count that reaches the panel is the budget the job was given
(``docs/prd/research-assistant.md`` R2).
"""

from __future__ import annotations

import json
import logging
import os
import re
import tempfile
from dataclasses import dataclass
from datetime import date
from pathlib import Path
from typing import Any, Awaitable, Callable, Dict, List, Optional, Tuple
from urllib.parse import urlparse

from app.application.services.tool_loop import run_tool_loop

logger = logging.getLogger("ruoxi.py")

# Twelve steps is a plan, several searches and a handful of fetches: enough for
# "compare X and Y and tell me what changed", and still a cap a review can see.
RESEARCH_STEP_BUDGET = 12

# A plan the panel can read at a glance. More than five sub-questions is not a
# plan, it is the question again with line breaks.
RESEARCH_PLAN_MAX = 5
_PLAN_QUESTION_MAX_CHARS = 200


@dataclass(frozen=True)
class ResearchStep:
    """One tool step of a running job, as the panel is told about it."""

    step: int
    of: int
    tool: str

    def as_params(self) -> dict[str, object]:
        return {"step": self.step, "of": self.of, "tool": self.tool}


StepCallback = Callable[[ResearchStep], Awaitable[None]]


# ---------------------------------------------------------------------------
# R5 — provenance: a brief may only cite a page the job actually read
# ---------------------------------------------------------------------------

# A tool answers a read page with this header before its text
# (``infrastructure/tools/web.py``: ``read_page_header``, ``Title: …\n\nURL: …\n\n``).
# The header is the only place a *fetched* URL comes from: a search result and a
# page's own prose both contain URLs, and neither is a source. The producer and
# this reader are pinned together by a test that feeds the real header in.
_READ_PAGE_RE = re.compile(r"\ATitle:[^\n]*\n+URL:\s*(\S+)\s*\n")

# A URL as the brief may carry it: a markdown link target or a bare one. The
# character class excludes the closing bracket so a link's target ends cleanly.
_CITED_URL_RE = re.compile(r"https?://[^\s<>\"'()\[\]]+")

# One finding is one bullet, however the model chose to number it.
_FINDING_RE = re.compile(r"^\s*(?:[-*+]|\d+[.)])\s+(.*\S)\s*$")

_NOTHING_SOURCED = (
    "This job could not produce a sourced brief. None of what it found could "
    "be tied to a page it actually read, and a finding with no source is not "
    "one this app will print."
)


def _normalize_url(url: str) -> str:
    """Two ways of writing one page are one source.

    A fragment is the reader's position in a page, not a different page, and a
    trailing slash is the same path spelled twice. The scheme and host are
    case-insensitive; the path and query are not.
    """
    parsed = urlparse(url.strip())
    if parsed.scheme.lower() not in ("http", "https") or not parsed.netloc:
        return ""
    path = parsed.path.rstrip("/") or "/"
    query = f"?{parsed.query}" if parsed.query else ""
    return f"{parsed.scheme.lower()}://{parsed.netloc.lower()}{path}{query}"


class FetchedPages:
    """The pages a job actually read, in the order it read them.

    Filled from the tool results the loop shows the model, so a page the job
    only saw in a search result is never in here — the difference between the
    two lists is what the brief is checked against.
    """

    def __init__(self) -> None:
        self._pages: Dict[str, str] = {}

    def record(self, tool_name: str, tool_result: str) -> None:
        if tool_name != "web_fetch":
            return
        match = _READ_PAGE_RE.match(tool_result or "")
        if match is None:
            return  # a refusal, an HTTP error or a network failure read nothing
        key = _normalize_url(match.group(1))
        if key and key not in self._pages:
            # The URL the fetcher ended at, after every redirect hop.
            self._pages[key] = match.group(1)

    def has(self, url: str) -> bool:
        return _normalize_url(url) in self._pages

    def source(self, url: str) -> str:
        return self._pages[_normalize_url(url)]

    def urls(self) -> List[str]:
        return list(self._pages.values())


def _split_sections(brief: str) -> List[Tuple[str, List[str]]]:
    """A brief as (heading, body lines), with the preamble under an empty heading."""
    sections: List[Tuple[str, List[str]]] = [("", [])]
    for line in brief.splitlines():
        if line.lstrip().startswith("#"):
            sections.append((line, []))
        else:
            sections[-1][1].append(line)
    return sections


def _named(heading: str, word: str) -> bool:
    """Whether a heading is about ``word``, tolerating numbering and case."""
    return word in heading.lstrip("#").strip().lower()


def _cited_urls(line: str) -> List[str]:
    return [match.rstrip(".,;:") for match in _CITED_URL_RE.findall(line)]


def enforce_citations(brief: str, pages: FetchedPages) -> Tuple[str, int]:
    """Drop every finding the job cannot tie to a page it read, then rebuild sources.

    A finding is a bullet: it states one fact and names where it came from. It
    survives only when at least one URL it names is a page the job fetched — a
    URL from a search result, a page's prose, or the model's memory is not a
    source, and printing it would be the uncited answer this product refuses to
    ship. The Sources list is rebuilt from the survivors, so it can never offer
    a link the findings do not use. A brief left with no findings at all is
    replaced by a statement of that, rather than a summary asserting the facts
    that were just dropped.

    Returns the brief and how many findings were dropped.
    """
    sections = _split_sections(brief)
    scoped = [i for i, (heading, _) in enumerate(sections) if _named(heading, "finding")]
    # A model that ignored the shape still gets its bullets checked: the whole
    # brief is scanned when no findings heading names the place to look.
    scan = scoped or list(range(len(sections)))

    kept: Dict[int, List[str]] = {}
    cited: List[str] = []
    dropped = 0
    seen_finding = False
    for index in scan:
        for line in sections[index][1]:
            match = _FINDING_RE.match(line)
            if match is None:
                continue
            seen_finding = True
            sources = [url for url in _cited_urls(line) if pages.has(url)]
            if not sources:
                dropped += 1
                continue
            kept.setdefault(index, []).append(line)
            for url in sources:
                if pages.source(url) not in cited:
                    cited.append(pages.source(url))

    if not seen_finding:
        # No bullet in the brief: there is no finding to police, and a prose
        # answer is left exactly as the model wrote it.
        return brief, 0

    if not kept:
        return _NOTHING_SOURCED, dropped

    rebuilt: List[str] = []
    sources_done = any(_named(heading, "source") for heading, _ in sections)
    for index, (heading, body) in enumerate(sections):
        if index == 0 and not heading:
            rebuilt.extend(body)
            continue
        rebuilt.append(heading)
        if _named(heading, "source") and cited:
            rebuilt.extend(f"- {url}" for url in cited)
            sources_done = True
            continue
        if index in kept:
            rebuilt.extend(kept[index])
            continue
        if index in scan and _named(heading, "finding"):
            continue  # every finding in this section was dropped
        rebuilt.extend(body)

    if cited and not sources_done:
        rebuilt.extend(["", "## Sources", *(f"- {url}" for url in cited)])

    cleaned = "\n".join(rebuilt)
    if brief.endswith("\n"):
        cleaned += "\n"
    return cleaned, dropped


@dataclass(frozen=True)
class ResearchPlan:
    """The sub-questions a job intends to answer, in the order it will answer them.

    Written before the first search, so a job that spends its budget on one
    narrow source is a plan a reviewer can see rather than a habit: the panel is
    told this list first, and the brief is asked to answer it in this order.
    """

    sub_questions: Tuple[str, ...]

    def as_params(self) -> dict[str, object]:
        return {"sub_questions": list(self.sub_questions)}

    def block(self) -> str:
        """What the briefing model is told: the plan, numbered, in order."""
        lines = ["This job answers these sub-questions, in this order:"]
        lines.extend(
            f"{index}. {question}"
            for index, question in enumerate(self.sub_questions, 1)
        )
        lines.append(
            "Answer them in that order. Say plainly which ones you could not "
            "source instead of leaving one out."
        )
        return "\n".join(lines)


PlanCallback = Callable[[ResearchPlan], Awaitable[None]]


_PLAN_INSTRUCTION = (
    "You are planning a research job for Ruoxi, a study companion. Read the "
    "question and write the sub-questions an answer must settle, in the order a "
    "reader needs them. They are the plan the job will follow: no more than "
    f"{RESEARCH_PLAN_MAX}, each answerable from a web source, no restatement of "
    "the question itself. Reply with STRICT JSON only, no prose:\n"
    '{"sub_questions": [str, ...]}'
)


def parse_plan(text: str) -> Tuple[str, ...]:
    """Read a plan out of a model's reply, keeping order and dropping noise.

    The reply is a model's, so it arrives fenced, bare, or not at all: fenced JSON
    is unwrapped, a bare list is accepted beside the documented object, and
    anything unparseable is an empty plan rather than an exception — the job
    falls back to the question rather than failing to start.
    """
    stripped = text.strip()
    fenced = re.search(r"```(?:json)?\s*(.*?)```", stripped, re.DOTALL)
    if fenced:
        stripped = fenced.group(1).strip()
    try:
        data = json.loads(stripped)
    except (json.JSONDecodeError, TypeError):
        return ()
    if isinstance(data, dict):
        data = data.get("sub_questions") or data.get("questions") or []
    if not isinstance(data, list):
        return ()
    questions: List[str] = []
    for item in data:
        question = " ".join(str(item).split())[:_PLAN_QUESTION_MAX_CHARS]
        if question and question not in questions:
            questions.append(question)
        if len(questions) >= RESEARCH_PLAN_MAX:
            break
    return tuple(questions)


async def plan_research(*, job: ResearchJob, llm_client: Any) -> ResearchPlan:
    """Ask the model what the job should settle, before it looks anything up.

    The call carries no tools: a plan produced by searching is the habit this
    requirement removes. A provider that fails or answers prose leaves the job
    with the question itself as its one sub-question, so a model having a bad
    day never means a job that cannot run.
    """
    messages = [
        {"role": "system", "content": _PLAN_INSTRUCTION},
        {"role": "user", "content": job.question},
    ]
    try:
        response = await llm_client.chat_completion(
            messages=messages, tools=None, streaming=False
        )
    except Exception as exc:  # noqa: BLE001 — a plan is optional, the job is not
        logger.warning("research plan | model failed: %s", exc)
        return ResearchPlan(sub_questions=(job.question,))
    reply = response.get("response") if isinstance(response, dict) else None
    questions = parse_plan(str(reply or ""))
    if not questions:
        logger.info("research plan | no plan in the reply; the question is the plan")
        return ResearchPlan(sub_questions=(job.question,))
    return ResearchPlan(sub_questions=questions)


@dataclass(frozen=True)
class ResearchJob:
    """A question to research, with the step budget it is allowed to spend."""

    question: str
    budget: int = RESEARCH_STEP_BUDGET

    def __post_init__(self) -> None:
        if not self.question.strip():
            raise ValueError("a research job needs a question")
        if self.budget < 1:
            raise ValueError("a research job needs at least one step of budget")


async def run_research_job(
    *,
    job: ResearchJob,
    llm_client: Any,
    tool_registry: Any,
    messages: List[dict[str, Any]],
    on_step: Optional[StepCallback] = None,
    on_plan: Optional[PlanCallback] = None,
    should_stop: Optional[Callable[[], bool]] = None,
) -> Tuple[Optional[str], List[str]]:
    """Run one job under its own budget and return (brief, tools_used).

    The job plans first: the sub-questions are written and reported before any
    tool runs, and the loop is then briefed with them in order. The loop itself
    is handed ``job.budget`` rather than the ask's three, and every executed tool
    is reported with the step number and the budget it came out of, so the panel
    can show "Step 5 of 12" without knowing either number itself. ``should_stop``
    is the caller's Esc: a stopped job returns ``(None, tools)`` and the caller
    settles the turn as aborted.
    """
    if should_stop is not None and should_stop():
        return None, []

    plan = await plan_research(job=job, llm_client=llm_client)
    if on_plan is not None:
        await on_plan(plan)

    reported = 0
    pages = FetchedPages()

    async def report(tool_name: str) -> None:
        nonlocal reported
        reported += 1
        if on_step is not None:
            await on_step(ResearchStep(step=reported, of=job.budget, tool=tool_name))

    async def record(tool_name: str, tool_result: str) -> None:
        pages.record(tool_name, tool_result)

    brief, tools_used = await run_tool_loop(
        llm_client=llm_client,
        tool_registry=tool_registry,
        messages=[*messages, {"role": "system", "content": plan.block()}],
        max_iterations=job.budget,
        on_progress=report,
        on_tool_result=record,
        wrap_up_on_exhaustion=True,
        should_stop=should_stop,
    )
    if brief is None:
        return None, tools_used  # the caller's Esc: nothing is emitted
    brief, dropped = enforce_citations(brief, pages)
    if dropped:
        logger.info(
            "research brief | dropped %d finding(s) with no fetched source", dropped
        )
    return brief, tools_used


# ---------------------------------------------------------------------------
# R7 — a finished brief is kept: memory with its sources, and a vault note
# ---------------------------------------------------------------------------

#: Where the shell's Settings put the Obsidian vault (meeting-secretary R5 owns
#: the folder). The shell resolves it once and hands it to the sidecar at spawn,
#: the way the search key travels, so the brain reads a path rather than a guess.
VAULT_ENV = "RUOXI_VAULT_PATH"

#: Research notes get a folder of their own inside the vault: a brief is not a
#: meeting, and appending it to the day's note would mix two kinds of note.
NOTE_FOLDER = "research"

_SLUG_MAX_CHARS = 60

#: The sidecar's upstream write: `memory.save` (RFC-0008:65) answers the written
#: id, or the existing one when an identical note is already there (RFC-0011 D1).
SaveBriefCallback = Callable[[dict[str, Any]], Awaitable[dict[str, Any]]]


def cited_sources(brief: str) -> List[str]:
    """The pages a brief cites, once each, in the order it cites them.

    R5 has already dropped every finding that names anything but a page the job
    fetched, so a URL left in the brief is provenance: these are the refs the
    memory note carries. Two spellings of one page (a fragment, a trailing
    slash) are one source; the first spelling the brief used is the one kept.
    """
    sources: Dict[str, str] = {}
    for url in _CITED_URL_RE.findall(brief):
        url = url.rstrip(".,;:")
        key = _normalize_url(url)
        if key and key not in sources:
            sources[key] = url
    return list(sources.values())


def _slug(text: str) -> str:
    """A file-name-safe stem from a question, short enough to read in a list."""
    slug = "-".join(re.findall(r"[a-z0-9]+", text.lower()))[:_SLUG_MAX_CHARS]
    return slug.strip("-") or "research"


def render_brief_note(question: str, brief: str) -> str:
    """One markdown note: the question as its title, the brief beneath it."""
    title = " ".join(question.split())
    return f"# {title}\n\n{brief.strip(chr(10))}\n"


def write_vault_note(vault: Path | str, day: str, question: str, text: str) -> Path:
    """Write one research note inside the vault, never over a note already there.

    The note is created with `os.link` from a temp file written in the same
    folder: the link is atomic and fails when the target exists, so an existing
    note is never replaced and the collision is resolved by taking the next
    free name instead (`-2`, `-3`, …). The folder is checked to resolve inside
    the vault, so a symlink cannot walk the write out of it.
    """
    root = Path(vault)
    if not root.is_dir():
        raise ValueError(f"the vault {root} is not a directory that exists")
    folder = root / NOTE_FOLDER
    folder.mkdir(exist_ok=True)
    if not folder.resolve().is_relative_to(root.resolve()):
        raise ValueError(
            f"{folder} resolves outside the vault {root}; refusing to write there"
        )

    base = f"{day}-{_slug(question)}"
    handle, temp = tempfile.mkstemp(prefix=".research-", suffix=".tmp", dir=folder)
    temp_path = Path(temp)
    try:
        with os.fdopen(handle, "w", encoding="utf-8", newline="\n") as stream:
            stream.write(text)
            stream.flush()
            os.fsync(stream.fileno())
        index = 1
        while True:
            name = f"{base}.md" if index == 1 else f"{base}-{index}.md"
            target = folder / name
            try:
                os.link(temp_path, target)
            except FileExistsError:
                index += 1
                continue
            return target
    finally:
        temp_path.unlink(missing_ok=True)


@dataclass(frozen=True)
class SavedBrief:
    """What became of a finished brief: its memory id and, if written, its note."""

    memory_id: Optional[str]
    note: Optional[str]

    def as_params(self) -> dict[str, object]:
        return {"memory_id": self.memory_id, "note": self.note}


async def save_brief(
    *,
    question: str,
    brief: str,
    memory: SaveBriefCallback,
    vault: Optional[Path | str] = None,
    day: Optional[str] = None,
) -> SavedBrief:
    """Keep a finished brief: in memory with its sources, and in the vault if one is set.

    Memory is the destination the ask path already uses, so a brief is found
    again the way an answer is; the sources R5 let survive are its `source_refs`,
    which is what makes the saved note independently verifiable. The vault note
    is one file per brief, never a rewrite of one already there.

    A brief with no cited page has nothing to keep: R5 already replaced it with a
    statement that nothing could be sourced, and storing it would be storing the
    provenance-free answer this product refuses. A save that memory says it
    already has (an identical note) is not filed again either.
    """
    sources = cited_sources(brief)
    if not sources:
        return SavedBrief(memory_id=None, note=None)
    saved = await memory(
        {
            "title": " ".join(question.split()),
            "body": brief,
            "tags": ["research"],
            "source_refs": sources,
            "origin": "research",
        }
    )
    memory_id = str(saved["id"]) if saved.get("id") else None
    if saved.get("created") is False:
        return SavedBrief(memory_id=memory_id, note=None)
    note = None
    if vault:
        note = str(
            write_vault_note(
                vault,
                day or date.today().isoformat(),
                question,
                render_brief_note(question, brief),
            )
        )
    return SavedBrief(memory_id=memory_id, note=note)
