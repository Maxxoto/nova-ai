#!/usr/bin/env python3
"""Feature queue for the nova-ai autonomy loop.

The loop keeps one PRD per feature in ``docs/prd/<feature>.md``. Each PRD opens
with frontmatter the loop reads:

    ---
    feature: bundle-python-runtime
    branch: feat/bundle-python-runtime
    base: stage
    order: 10
    depends: []
    ---

``branch`` and ``base`` are optional; they default to ``feat/<filename>`` and the
``FEATURE_BASE`` value in ``docs/autonomy/config.env``. ``depends`` lists other
feature slugs.

Requirements are checkbox lines. ``- [ ] R2 ...`` is open work, ``- [x] R2 ...``
is done, and ``- [ ] R2 ... (blocked: why)`` waits for a human.

Subcommands::

    list --rev <ref>     every feature and its state, as JSON
    next --rev <ref>     the next job as JSON, exit 1 when there is none
    get <slug> <key>     one frontmatter value (feature|branch|base|title)
    deps <slug>          the dependency slugs, one per line

``--rev`` reads the PRDs out of a git ref (``origin/stage``) instead of the
working tree, so the precheck answers the same way no matter which feature
branch a worktree happens to be on.
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PRD_DIR = "docs/prd"
CONFIG = ROOT / "docs" / "autonomy" / "config.env"
UPSTREAM = "Maxxoto/nova-ai"
FORK_OWNER = "nova-ruoxi"

FRONTMATTER = re.compile(r"\A---\s*\n(.*?)\n---\s*(?:\n|\Z)", re.S)
REQUIREMENT = re.compile(r"^- \[( |x|X)\] (R[A-Za-z0-9_.-]+)")
HEADING = re.compile(r"^#\s+(.+)$", re.M)


# --------------------------------------------------------------------------
# configuration


def config() -> dict[str, str]:
    values: dict[str, str] = {}
    if CONFIG.exists():
        for line in CONFIG.read_text().splitlines():
            line = line.strip()
            if not line or line.startswith("#") or "=" not in line:
                continue
            key, _, value = line.partition("=")
            values[key.strip()] = value.strip().strip("'\"")
    values.setdefault("FEATURE_BASE", "stage")
    return values


def git(*args: str) -> str:
    proc = subprocess.run(
        ["git", *args], cwd=ROOT, capture_output=True, text=True, check=False
    )
    if proc.returncode != 0:
        raise RuntimeError(proc.stderr.strip() or f"git {' '.join(args)} failed")
    return proc.stdout


def git_ok(*args: str) -> bool:
    return subprocess.run(
        ["git", *args], cwd=ROOT, capture_output=True, text=True, check=False
    ).returncode == 0


# --------------------------------------------------------------------------
# reading PRDs


def prd_texts(rev: str | None) -> dict[str, str]:
    if rev:
        listing = git("ls-tree", "-r", "--name-only", rev, PRD_DIR)
        names = [
            line
            for line in listing.splitlines()
            if line.endswith(".md") and not line.endswith("/README.md")
        ]
        return {Path(name).stem: git("show", f"{rev}:{name}") for name in names}
    directory = ROOT / PRD_DIR
    if not directory.is_dir():
        return {}
    return {
        path.stem: path.read_text()
        for path in sorted(directory.glob("*.md"))
        if path.name != "README.md"
    }


def parse_frontmatter(text: str) -> dict[str, object]:
    match = FRONTMATTER.match(text)
    if not match:
        return {}
    data: dict[str, object] = {}
    key = ""
    for raw in match.group(1).splitlines():
        if not raw.strip() or raw.lstrip().startswith("#"):
            continue
        stripped = raw.strip()
        if stripped.startswith("- ") and key:
            bucket = data.setdefault(key, [])
            if isinstance(bucket, list):
                bucket.append(stripped[2:].strip().strip("'\""))
            continue
        name, _, value = raw.partition(":")
        name = name.strip()
        if not name:
            continue
        key = name
        value = value.strip()
        if value.startswith("[") and value.endswith("]"):
            inner = value[1:-1].strip()
            data[name] = [
                item.strip().strip("'\"") for item in inner.split(",") if item.strip()
            ]
        elif value == "":
            data[name] = []
        else:
            data[name] = value.strip("'\"")
    return data


def requirements(text: str) -> tuple[list[str], list[str], list[str]]:
    """Split the checkbox lines into checked, unchecked and blocked requirement ids.

    A requirement owns every line until the next requirement or heading, so a
    `(blocked: ...)` marker reads correctly when it lands on a wrapped line.
    """
    body = FRONTMATTER.sub("", text, count=1).splitlines()
    checked: list[str] = []
    unchecked: list[str] = []
    blocked: list[str] = []
    current: list[object] | None = None

    def flush() -> None:
        nonlocal current
        if current is None:
            return
        ident, done, chunk = current
        if done:
            checked.append(ident)  # type: ignore[arg-type]
        elif any("(blocked" in line for line in chunk):  # type: ignore[union-attr]
            blocked.append(ident)  # type: ignore[arg-type]
        else:
            unchecked.append(ident)  # type: ignore[arg-type]
        current = None

    for line in body:
        match = REQUIREMENT.match(line)
        if match:
            flush()
            current = [match.group(2), match.group(1).lower() == "x", [line]]
            continue
        if line.startswith("#"):
            flush()
            continue
        if current is not None:
            current[2].append(line)  # type: ignore[union-attr]
    flush()
    return checked, unchecked, blocked


def load(rev: str | None) -> list[dict[str, object]]:
    settings = config()
    features: list[dict[str, object]] = []
    for slug, text in prd_texts(rev).items():
        meta = parse_frontmatter(text)
        checked, unchecked, blocked = requirements(text)
        heading = HEADING.search(FRONTMATTER.sub("", text, count=1))
        depends = meta.get("depends") or []
        if isinstance(depends, str):
            depends = [depends]
        order = str(meta.get("order") or "")
        features.append(
            {
                "slug": slug,
                "feature": str(meta.get("feature") or slug),
                "branch": str(meta.get("branch") or f"feat/{slug}"),
                "base": str(meta.get("base") or settings["FEATURE_BASE"]),
                "depends": [str(dep) for dep in depends],
                "order": int(order) if order.isdigit() else 0,
                "title": heading.group(1).strip() if heading else str(meta.get("feature") or slug),
                "checked": checked,
                "unchecked": unchecked,
                "blocked": blocked,
            }
        )
    features.sort(key=lambda item: (item["order"], str(item["slug"])))
    return features


# --------------------------------------------------------------------------
# repository and GitHub state


def pr_state(branch: str) -> str:
    """open | merged | closed | none | unknown for this feature branch."""
    queries = (
        ["--head", f"{FORK_OWNER}:{branch}"],
        ["--head", branch],
    )
    for query in queries:
        proc = subprocess.run(
            [
                "gh",
                "pr",
                "list",
                "--repo",
                UPSTREAM,
                *query,
                "--state",
                "all",
                "--json",
                "number,state,url",
                "--limit",
                "5",
            ],
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=False,
        )
        if proc.returncode != 0:
            continue
        try:
            found = json.loads(proc.stdout or "[]")
        except json.JSONDecodeError:
            continue
        for pr in found:
            state = str(pr.get("state", "")).lower()
            if state in {"open", "merged"}:
                return state
        if found:
            return "closed"
    return "none"


def contained(branch: str, base: str) -> bool:
    """True when <branch> is already an ancestor of <base>."""
    for ref in (f"origin/{branch}", branch):
        if git_ok("rev-parse", "--verify", "--quiet", f"{ref}^{{commit}}"):
            return git_ok("merge-base", "--is-ancestor", ref, f"origin/{base}")
    return False


def dependency_blockers(
    feature: dict[str, object], features: list[dict[str, object]]
) -> list[str]:
    """Dependencies that are neither on the feature's base branch nor in main."""
    by_slug = {str(item["slug"]): item for item in features}
    by_name = {str(item["feature"]): item for item in features}
    base = str(feature["base"])
    waiting: list[str] = []
    for dep in feature["depends"]:  # type: ignore[union-attr]
        target = by_slug.get(str(dep)) or by_name.get(str(dep))
        if target is None:
            waiting.append(f"{dep} (no PRD in docs/prd)")
            continue
        branch = str(target["branch"])
        if contained(branch, base) or contained(branch, "main"):
            continue
        waiting.append(f"{dep} (branch {branch} is not on {base} or main yet)")
    return waiting


# --------------------------------------------------------------------------
# selection


def choose(features: list[dict[str, object]]) -> dict[str, object] | None:
    # 1. A feature whose requirements are all done but which has no pull request
    #    yet must be published before anything new starts.
    for feature in features:
        if feature["unchecked"] or not feature["checked"]:
            continue
        if pr_state(str(feature["branch"])) != "none":
            continue
        waiting = dependency_blockers(feature, features)
        if waiting:
            continue
        return {**feature, "job": "publish", "reason": "all requirements are checked"}

    # 2. Otherwise work the oldest PRD that still has open, unblocked
    #    requirements, no open or merged pull request, and satisfied dependencies.
    for feature in features:
        if not feature["unchecked"]:
            continue
        if pr_state(str(feature["branch"])) in {"open", "merged"}:
            continue
        waiting = dependency_blockers(feature, features)
        if waiting:
            continue
        return {**feature, "job": "work", "reason": "open requirements remain"}

    return None


# --------------------------------------------------------------------------
# CLI


def main(argv: list[str]) -> int:
    rev: str | None = None
    args: list[str] = []
    index = 0
    while index < len(argv):
        if argv[index] == "--rev":
            rev = argv[index + 1]
            index += 2
            continue
        args.append(argv[index])
        index += 1

    command = args[0] if args else "list"
    features = load(rev)

    if command == "list":
        print(json.dumps(features, indent=2))
        return 0

    if command == "next":
        feature = choose(features)
        if feature is None:
            print(json.dumps({"job": "idle", "reason": "no eligible feature"}))
            return 1
        print(json.dumps(feature, indent=2))
        return 0

    if command == "get" and len(args) >= 3:
        slug, key = args[1], args[2]
        for feature in features:
            if feature["slug"] == slug or feature["feature"] == slug:
                print(feature.get(key, ""))
                return 0
        return 1

    if command == "deps" and len(args) >= 2:
        slug = args[1]
        for feature in features:
            if feature["slug"] == slug or feature["feature"] == slug:
                for dep in feature["depends"]:  # type: ignore[union-attr]
                    print(dep)
                return 0
        return 1

    print(__doc__ or "", file=sys.stderr)
    return 2


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except RuntimeError as error:
        print(f"features: {error}", file=sys.stderr)
        sys.exit(2)
