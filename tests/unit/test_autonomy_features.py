"""The autonomy queue must keep answering with a job, even before anything merges.

These tests pin the two behaviours the loop depends on:

* a feature with an open or merged pull request is skipped, never waited on;
* when no requirement is left, the queue answers ``propose`` once, and ``idle``
  while that proposal is still under review.

Everything that reaches git or GitHub is monkeypatched: the queue's decisions are
pure, and a test that shells out to ``gh`` is not a test of the queue.
"""

from __future__ import annotations

import importlib.util
from pathlib import Path

import pytest

SCRIPT = Path(__file__).resolve().parents[2] / "scripts" / "autonomy" / "features.py"
spec = importlib.util.spec_from_file_location("autonomy_features", SCRIPT)
features = importlib.util.module_from_spec(spec)
assert spec.loader is not None
spec.loader.exec_module(features)


GOOD_PRD = """---
feature: demo
branch: feat/demo
base: stage
surface: harness
depends: []
---

# Demo feature

## 3. Requirements

- [ ] R1 — When the thing happens, the system shall respond.
  - Serves: the problem sentence it removes
  - Gate: `true` → exit 0
- [x] R2 — Done already.
  - Serves: something else
  - Gate: `true` → exit 0
"""


def feature(**overrides):
    base = {
        "slug": "demo",
        "feature": "demo",
        "surface": "harness",
        "branch": "feat/demo",
        "base": "stage",
        "depends": [],
        "order": 10,
        "title": "Demo feature",
        "checked": [],
        "unchecked": ["R1"],
        "blocked": [],
    }
    base.update(overrides)
    return base


# ---------------------------------------------------------------------------
# reading a PRD


def test_requirements_splits_checked_open_and_blocked():
    text = (
        "---\nfeature: demo\n---\n\n"
        "- [ ] R1 — open.\n"
        "  - Gate: `true`\n"
        "- [x] R2 — done.\n"
        "- [ ] R3 — waits on a human\n"
        "  (blocked: needs a credential)\n"
    )
    checked, unchecked, blocked = features.requirements(text)
    assert checked == ["R2"]
    assert unchecked == ["R1"]
    assert blocked == ["R3"]


def test_prd_check_accepts_a_queueable_prd():
    assert features.prd_check(GOOD_PRD) == []


def test_prd_check_reports_every_requirement_without_a_gate():
    text = GOOD_PRD.replace("  - Gate: `true` → exit 0\n- [x] R2", "\n- [x] R2", 1)
    problems = features.prd_check(text)
    assert any("R1 has no `Gate:` command" in problem for problem in problems)


def test_prd_check_rejects_a_prd_without_frontmatter():
    problems = features.prd_check("# Demo\n\n- [ ] R1 — x\n  - Gate: `true`\n  - Serves: y\n")
    assert any("frontmatter" in problem for problem in problems)


def test_prd_check_rejects_a_prd_without_requirements():
    problems = features.prd_check("---\nfeature: demo\nbase: stage\n---\n\n# Demo\n")
    assert any("requirement lines" in problem for problem in problems)


def test_prd_check_lets_a_blocked_requirement_wait_without_a_gate():
    text = (
        "---\nfeature: demo\nbase: stage\nsurface: shell\n---\n\n# Demo\n\n"
        "- [ ] R1 — Signs the build. (blocked: needs a paid certificate)\n"
        "- [ ] R2 — Fails loudly without one.\n"
        "  - Serves: an unsigned artifact shipped\n"
        "  - Gate: `true` → exit 0\n"
    )
    assert features.prd_check(text) == []


def test_prd_check_rejects_a_prd_where_every_requirement_is_blocked():
    text = (
        "---\nfeature: demo\nbase: stage\nsurface: harness\n---\n\n# Demo\n\n"
        "- [ ] R1 — Signs the build. (blocked: needs a paid certificate)\n"
    )
    problems = features.prd_check(text)
    assert any("queues no work" in problem for problem in problems)


def test_prd_check_requires_the_surface_it_serves():
    text = GOOD_PRD.replace("surface: harness\n", "")
    problems = features.prd_check(text)
    assert any("missing `surface:`" in problem for problem in problems)


def test_prd_check_rejects_a_surface_outside_the_desktop_app():
    text = GOOD_PRD.replace("surface: harness", "surface: telegram")
    problems = features.prd_check(text)
    assert any("outside the desktop app" in problem for problem in problems)


# ---------------------------------------------------------------------------
# choosing a job


@pytest.fixture
def no_pull_requests(monkeypatch):
    monkeypatch.setattr(features, "pr_state", lambda branch: "none")
    monkeypatch.setattr(features, "dependency_blockers", lambda item, items: [])
    monkeypatch.setattr(features, "open_proposals", lambda prefix: [])
    monkeypatch.setattr(features, "backlog_ref", lambda settings=None: "fork/backlog")
    monkeypatch.setattr(
        features,
        "config",
        lambda: {
            "FEATURE_BASE": "stage",
            "BACKLOG_BRANCH": "backlog",
            "PRD_BRANCH_PREFIX": "prd/",
        },
    )
    return monkeypatch


def test_choose_works_a_feature_with_open_requirements(no_pull_requests):
    assert features.choose([feature()])["job"] == "work"


def test_choose_publishes_a_finished_feature(no_pull_requests):
    finished = feature(checked=["R1"], unchecked=[])
    job = features.choose([finished])
    assert job["job"] == "publish"


def test_choose_never_waits_for_a_feature_whose_pr_is_open(no_pull_requests):
    no_pull_requests.setattr(
        features, "pr_state", lambda branch: "open" if branch == "feat/demo" else "none"
    )
    waiting = feature(slug="demo", branch="feat/demo")
    next_one = feature(slug="later", branch="feat/later")
    job = features.choose([waiting, next_one])
    assert job["slug"] == "later"
    assert job["job"] == "work"


def test_choose_never_works_a_prd_outside_the_desktop_app(no_pull_requests):
    telegram = feature(slug="telegram-memory", branch="feat/telegram-memory", surface="telegram")
    job = features.choose([telegram])
    assert job["job"] == "propose"
    assert "surface" not in job


def test_choose_skips_a_prd_that_names_no_surface(no_pull_requests):
    unnamed = feature(slug="unscoped", branch="feat/unscoped", surface="")
    job = features.choose([unnamed])
    assert job["job"] == "propose"


def test_choose_never_publishes_a_prd_outside_the_desktop_app(no_pull_requests):
    finished = feature(
        slug="telegram-memory",
        branch="feat/telegram-memory",
        surface="telegram",
        checked=["R1"],
        unchecked=[],
    )
    job = features.choose([finished])
    assert job["job"] == "propose"


def test_choose_proposes_a_prd_when_nothing_is_left(no_pull_requests):
    no_pull_requests.setattr(features, "pr_state", lambda branch: "merged")
    job = features.choose([feature(checked=["R1"], unchecked=[])])
    assert job["job"] == "propose"
    assert job["backlog"] == "fork/backlog"
    assert job["template"] == "docs/templates/prd.md"
    assert job["branch_prefix"] == "prd/"


def test_choose_is_idle_while_a_proposal_waits_for_review(no_pull_requests):
    no_pull_requests.setattr(
        features,
        "open_proposals",
        lambda prefix: [
            {"number": 12, "headRefName": "prd/thing", "url": "https://example.test/12"}
        ],
    )
    no_pull_requests.setattr(features, "pr_state", lambda branch: "merged")
    job = features.choose([feature(checked=["R1"], unchecked=[])])
    assert job["job"] == "idle"
    assert job["pr"] == "https://example.test/12"


def test_choose_is_idle_when_no_ref_carries_the_backlog(no_pull_requests):
    no_pull_requests.setattr(features, "backlog_ref", lambda settings=None: "")
    no_pull_requests.setattr(features, "pr_state", lambda branch: "merged")
    job = features.choose([feature(checked=["R1"], unchecked=[])])
    assert job["job"] == "idle"
    assert "BACKLOG_BRANCH" in job["reason"]


# ---------------------------------------------------------------------------
# dependencies


def test_a_dependency_on_the_fork_is_carryable(monkeypatch):
    refs = {"fork/feat/dep", "origin/stage"}

    def fake_git_ok(*args):
        if args and args[0] == "rev-parse":
            return args[-1].split("^")[0] in refs
        return False

    monkeypatch.setattr(features, "git_ok", fake_git_ok)
    monkeypatch.setattr(features, "contained", lambda branch, base: False)
    dep = feature(slug="dep", feature="dep", branch="feat/dep")
    waiting = feature(slug="top", feature="top", branch="feat/top", depends=["dep"])
    assert features.dependency_blockers(waiting, [dep, waiting]) == []


def test_a_dependency_with_no_branch_anywhere_still_blocks(monkeypatch):
    monkeypatch.setattr(features, "git_ok", lambda *args: False)
    monkeypatch.setattr(features, "contained", lambda branch, base: False)
    dep = feature(slug="dep", feature="dep", branch="feat/dep")
    waiting = feature(slug="top", feature="top", branch="feat/top", depends=["dep"])
    blockers = features.dependency_blockers(waiting, [dep, waiting])
    assert blockers and "feat/dep" in blockers[0]
