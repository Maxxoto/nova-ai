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
import re
from dataclasses import dataclass
from typing import Any, Awaitable, Callable, List, Optional, Tuple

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

    async def report(tool_name: str) -> None:
        nonlocal reported
        reported += 1
        if on_step is not None:
            await on_step(ResearchStep(step=reported, of=job.budget, tool=tool_name))

    return await run_tool_loop(
        llm_client=llm_client,
        tool_registry=tool_registry,
        messages=[*messages, {"role": "system", "content": plan.block()}],
        max_iterations=job.budget,
        on_progress=report,
        wrap_up_on_exhaustion=True,
        should_stop=should_stop,
    )
