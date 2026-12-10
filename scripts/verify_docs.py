#!/usr/bin/env python3
"""Documentation links: every PRD names the RFC that governs it.

A PRD is the product half of a change. The RFC is the technical half: the decision,
the alternatives that lost, the measurement, and the way back. A PRD with no RFC is
a wish whose mechanism nobody wrote down, so the link is checked here rather than
remembered in review.

This is the repository half of the rule. `features.py rfc-check` is the queue half:
it also judges whether an RFC has the shape `docs/templates/rfc.md` asks for, so a
run cannot publish a decision document that is missing its rollback.

Checks:

* every `docs/prd/*.md` frontmatter carries `rfc: docs/rfc/RFC-NNNN-<slug>.md`;
* that path exists;
* every `docs/rfc/*.md` opens with `# RFC-<NNNN> — <title>`;
* the file name carries the same number as the heading;
* no two RFCs claim one number.

Run it as part of the repository gate: `uv run pytest -q` calls it through
`tests/unit/test_verify_docs.py`. It also runs alone:

    python3 scripts/verify_docs.py
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PRD_DIR = "docs/prd"
RFC_DIR = "docs/rfc"

RFC_REFERENCE = re.compile(r"^(?:docs/)?rfc/RFC-(\d{4})-[a-z0-9][a-z0-9-]*\.md$")
RFC_HEADING = re.compile(r"^#\s+RFC-(\d{4})\s+—\s+(\S.*)$", re.M)
FRONTMATTER = re.compile(r"\A---\s*\n(.*?)\n---\s*(?:\n|\Z)", re.S)


def frontmatter_value(text: str, key: str) -> str:
    match = FRONTMATTER.match(text)
    if not match:
        return ""
    for line in match.group(1).splitlines():
        name, _, value = line.partition(":")
        if name.strip() == key:
            return value.strip().strip("'\"")
    return ""


def rfc_numbers(text: str) -> str:
    match = RFC_HEADING.search(text)
    return match.group(1) if match else ""


def check(root: Path = ROOT) -> list[str]:
    """Every broken link and every malformed number, as a problem list."""
    problems: list[str] = []
    numbers: dict[str, str] = {}

    rfc_dir = root / RFC_DIR
    for path in sorted(rfc_dir.glob("*.md")) if rfc_dir.is_dir() else []:
        text = path.read_text(encoding="utf-8")
        number = rfc_numbers(text)
        if not number:
            problems.append(f"{RFC_DIR}/{path.name}: no `# RFC-<NNNN> — <title>` heading")
            continue
        if number in numbers:
            problems.append(
                f"{RFC_DIR}/{path.name}: RFC-{number} is already claimed by {numbers[number]}"
            )
        else:
            numbers[number] = path.name
        if not path.name.startswith(f"RFC-{number}-"):
            problems.append(f"{RFC_DIR}/{path.name}: the file name does not carry RFC-{number}")

    prd_dir = root / PRD_DIR
    for path in sorted(prd_dir.glob("*.md")) if prd_dir.is_dir() else []:
        if path.name == "README.md":
            continue
        text = path.read_text(encoding="utf-8")
        rfc = frontmatter_value(text, "rfc")
        if not rfc:
            problems.append(
                f"{PRD_DIR}/{path.name}: frontmatter is missing `rfc:` "
                "(the RFC that governs this decision)"
            )
            continue
        match = RFC_REFERENCE.match(rfc)
        if not match:
            problems.append(
                f"{PRD_DIR}/{path.name}: rfc `{rfc}` is not a `docs/rfc/RFC-<NNNN>-<slug>.md` path"
            )
            continue
        if not (root / rfc).is_file():
            problems.append(f"{PRD_DIR}/{path.name}: rfc `{rfc}` does not exist")
            continue
        if rfc_numbers((root / rfc).read_text(encoding="utf-8")) != match.group(1):
            problems.append(
                f"{PRD_DIR}/{path.name}: rfc `{rfc}` carries a different number in its heading"
            )
    return problems


def main(argv: list[str]) -> int:
    root = Path(argv[1]).resolve() if len(argv) > 1 else ROOT
    problems = check(root)
    for problem in problems:
        print(f"verify-docs: {problem}", file=sys.stderr)
    if problems:
        return 1
    prds = len([p for p in (root / PRD_DIR).glob("*.md") if p.name != "README.md"])
    rfcs = len(list((root / RFC_DIR).glob("*.md")))
    print(f"RFC LINKS OK — {prds} PRDs name an RFC, {rfcs} RFCs carry a unique number")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
