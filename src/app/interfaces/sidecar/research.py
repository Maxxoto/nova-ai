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

from dataclasses import dataclass
from typing import Any, Awaitable, Callable, List, Optional, Tuple

from app.application.services.tool_loop import run_tool_loop

# Twelve steps is a plan, several searches and a handful of fetches: enough for
# "compare X and Y and tell me what changed", and still a cap a review can see.
RESEARCH_STEP_BUDGET = 12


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
    should_stop: Optional[Callable[[], bool]] = None,
) -> Tuple[Optional[str], List[str]]:
    """Run one job under its own budget and return (brief, tools_used).

    The loop is handed ``job.budget`` rather than the ask's three, and every
    executed tool is reported with the step number and the budget it came out of,
    so the panel can show "Step 5 of 12" without knowing either number itself.
    ``should_stop`` is the caller's Esc: a stopped job returns ``(None, tools)``
    and the caller settles the turn as aborted.
    """
    reported = 0

    async def report(tool_name: str) -> None:
        nonlocal reported
        reported += 1
        if on_step is not None:
            await on_step(ResearchStep(step=reported, of=job.budget, tool=tool_name))

    return await run_tool_loop(
        llm_client=llm_client,
        tool_registry=tool_registry,
        messages=messages,
        max_iterations=job.budget,
        on_progress=report,
        wrap_up_on_exhaustion=True,
        should_stop=should_stop,
    )
