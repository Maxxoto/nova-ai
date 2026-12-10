"""Every PRD names the RFC that governs it, and every RFC owns its number.

The link is the only thing that makes the PRD/RFC pair reviewable: without it a
reader cannot tell whether the mechanism was decided or improvised, and nothing
catches a PRD that cites an RFC the tree does not carry.

The first test runs the checker over this checkout, so the rule is enforced by
`uv run pytest -q` in the repository gate. The rest build a small tree to prove
the checker fails for the reasons it claims.
"""

from __future__ import annotations

import importlib.util
import shutil
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("verify_docs", REPO / "scripts" / "verify_docs.py")
verify_docs = importlib.util.module_from_spec(SPEC)
assert SPEC.loader is not None
SPEC.loader.exec_module(verify_docs)


GOOD_PRD = """---
feature: demo
branch: feat/demo
base: stage
rfc: docs/rfc/RFC-0013-measure-the-backend.md
surface: shell
---

# Demo feature
"""

GOOD_RFC = """# RFC-0013 — Measure the backend before choosing it

- **Status:** Draft for review
"""


def tree(tmp_path: Path) -> Path:
    (tmp_path / "docs" / "prd").mkdir(parents=True)
    (tmp_path / "docs" / "rfc").mkdir(parents=True)
    (tmp_path / "docs" / "rfc" / "RFC-0013-measure-the-backend.md").write_text(GOOD_RFC)
    (tmp_path / "docs" / "prd" / "demo.md").write_text(GOOD_PRD)
    return tmp_path


def test_every_prd_in_this_checkout_names_an_rfc_that_exists():
    assert verify_docs.check(REPO) == []


def test_a_prd_with_no_rfc_is_reported(tmp_path):
    root = tree(tmp_path)
    (root / "docs" / "prd" / "demo.md").write_text(
        GOOD_PRD.replace("rfc: docs/rfc/RFC-0013-measure-the-backend.md\n", "")
    )

    problems = verify_docs.check(root)

    assert problems == [
        "docs/prd/demo.md: frontmatter is missing `rfc:` "
        "(the RFC that governs this decision)"
    ]


def test_a_prd_whose_rfc_is_not_there_is_reported(tmp_path):
    root = tree(tmp_path)
    (root / "docs" / "prd" / "demo.md").write_text(
        GOOD_PRD.replace("RFC-0013-measure-the-backend.md", "RFC-0014-missing.md")
    )

    problems = verify_docs.check(root)

    assert problems == [
        "docs/prd/demo.md: rfc `docs/rfc/RFC-0014-missing.md` does not exist"
    ]


def test_an_rfc_that_is_not_a_path_is_reported(tmp_path):
    root = tree(tmp_path)
    (root / "docs" / "prd" / "demo.md").write_text(
        GOOD_PRD.replace("docs/rfc/RFC-0013-measure-the-backend.md", "RFC-0013")
    )

    problems = verify_docs.check(root)

    assert problems == [
        "docs/prd/demo.md: rfc `RFC-0013` is not a `docs/rfc/RFC-<NNNN>-<slug>.md` path"
    ]


def test_two_rfcs_cannot_claim_one_number(tmp_path):
    root = tree(tmp_path)
    (root / "docs" / "rfc" / "RFC-0013-the-other-one.md").write_text(GOOD_RFC)

    problems = verify_docs.check(root)

    assert (
        "docs/rfc/RFC-0013-the-other-one.md: RFC-0013 is already claimed by "
        "RFC-0013-measure-the-backend.md" in problems
    )


def test_a_file_name_must_carry_the_heading_number(tmp_path):
    root = tree(tmp_path)
    path = root / "docs" / "rfc" / "RFC-0013-measure-the-backend.md"
    path.rename(root / "docs" / "rfc" / "RFC-0014-measure-the-backend.md")

    problems = verify_docs.check(root)

    assert "docs/rfc/RFC-0014-measure-the-backend.md: the file name does not carry RFC-0013" in problems


def test_a_missing_prd_directory_is_reported_not_skipped(tmp_path):
    root = tree(tmp_path)
    shutil.rmtree(root / "docs" / "prd")

    problems = verify_docs.check(root)

    assert problems == [
        "docs/prd: no PRDs found — a missing directory is a problem, not a pass"
    ]


def test_a_missing_rfc_directory_is_reported_not_skipped(tmp_path):
    root = tree(tmp_path)
    shutil.rmtree(root / "docs" / "rfc")

    problems = verify_docs.check(root)

    assert "docs/rfc: no RFCs found — a missing directory is a problem, not a pass" in problems


def test_a_prd_whose_rfc_heading_has_another_number_is_reported(tmp_path):
    root = tree(tmp_path)
    (root / "docs" / "rfc" / "RFC-0013-measure-the-backend.md").write_text(
        GOOD_RFC.replace("RFC-0013", "RFC-0014")
    )

    problems = verify_docs.check(root)

    assert (
        "docs/prd/demo.md: rfc `docs/rfc/RFC-0013-measure-the-backend.md` "
        "carries a different number in its heading" in problems
    )


def test_only_the_first_heading_counts_as_the_rfc_title(tmp_path):
    root = tree(tmp_path)
    (root / "docs" / "rfc" / "RFC-0013-measure-the-backend.md").write_text(
        "# Measure the backend\n\nProse.\n\n"
        "```bash\n# RFC-0013 — inside a code fence, not the title\n```\n"
    )

    problems = verify_docs.check(root)

    assert (
        "docs/rfc/RFC-0013-measure-the-backend.md: no `# RFC-<NNNN> — <title>` heading"
        in problems
    )


def test_an_rfc_path_without_the_docs_prefix_is_not_a_path(tmp_path):
    root = tree(tmp_path)
    (root / "docs" / "prd" / "demo.md").write_text(
        GOOD_PRD.replace(
            "docs/rfc/RFC-0013-measure-the-backend.md",
            "rfc/RFC-0013-measure-the-backend.md",
        )
    )

    problems = verify_docs.check(root)

    assert problems == [
        "docs/prd/demo.md: rfc `rfc/RFC-0013-measure-the-backend.md` is not a "
        "`docs/rfc/RFC-<NNNN>-<slug>.md` path"
    ]
