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
feature slugs. ``surface`` is required and must name one of ``SCOPE_SURFACES``:
the loop only queues work for the desktop app (shell, ui, sidecar, harness).

Requirements are checkbox lines. ``- [ ] R2 ...`` is open work, ``- [x] R2 ...``
is done, and ``- [ ] R2 ... (blocked: why)`` waits for a human.

Subcommands::

    list --rev <ref>     every feature and its state, as JSON
    next --rev <ref>     the next job as JSON, exit 1 only for job "idle"
    get <slug> <key>     one frontmatter value (feature|surface|branch|base|title)
    deps <slug>          the dependency slugs, one per line
    backlog-ref          the git ref that carries docs/prd/, or nothing
    prd-check <path>     validate a PRD a run wrote before it is published

``next`` answers one of four jobs: **publish** (a feature is finished and has no
pull request), **work** (a feature has open requirements), **propose** (nothing
left to build, so the run researches and proposes a new PRD), or **idle** (a
proposal is already waiting for review, or the backlog is unreachable).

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

# The desktop companion is the only thing this loop builds: the Tauri shell, its
# React UI, the Python brain sidecar that answers the panel, and the harness that
# sidecar runs on. A PRD names the surface it serves in `surface:`, and anything
# else — the Telegram daemon, the CLI, `legacy/` — is not queued, so a run cannot
# spend the seat on a front door the owner does not use. Widening this tuple is
# the only way to widen the loop's scope; see docs/autonomy/LOOP.md “Scope”.
SCOPE_SURFACES = ("shell", "ui", "sidecar", "harness")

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
    values.setdefault("PRD_BRANCH_PREFIX", "prd/")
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


def backlog_ref(settings: dict[str, str] | None = None) -> str:
    """The ref that carries the backlog: PRDs, the template and this script.

    The backlog is its own branch until it is merged into the feature base, so a
    run must not assume the base has it. Every candidate is checked for
    `docs/prd/README.md`, the file that marks a tree as carrying the backlog.
    """
    settings = settings or config()
    base = settings["FEATURE_BASE"]
    backlog = settings.get("BACKLOG_BRANCH", "").strip()
    candidates = [f"origin/{base}"]
    if backlog:
        candidates += [f"fork/{backlog}", f"origin/{backlog}", backlog]
    for ref in candidates:
        if git_ok("cat-file", "-e", f"{ref}:docs/prd/README.md"):
            return ref
    return ""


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


def requirement_chunks(text: str) -> list[tuple[str, bool, list[str]]]:
    """The (id, done, lines) of every requirement line, in document order.

    A requirement owns every line until the next requirement or heading, so a
    `(blocked: ...)` marker or a `Gate:` line reads correctly when it lands on a
    wrapped line.
    """
    body = FRONTMATTER.sub("", text, count=1).splitlines()
    chunks: list[tuple[str, bool, list[str]]] = []
    current: tuple[str, bool, list[str]] | None = None

    def flush() -> None:
        nonlocal current
        if current is not None:
            chunks.append(current)
        current = None

    for line in body:
        match = REQUIREMENT.match(line)
        if match:
            flush()
            current = (match.group(2), match.group(1).lower() == "x", [line])
            continue
        if line.startswith("#"):
            flush()
            continue
        if current is not None:
            current[2].append(line)
    flush()
    return chunks


def requirements(text: str) -> tuple[list[str], list[str], list[str]]:
    """Split the checkbox lines into checked, unchecked and blocked requirement ids."""
    checked: list[str] = []
    unchecked: list[str] = []
    blocked: list[str] = []
    for ident, done, chunk in requirement_chunks(text):
        if done:
            checked.append(ident)
        elif any("(blocked" in line for line in chunk):
            blocked.append(ident)
        else:
            unchecked.append(ident)
    return checked, unchecked, blocked


def prd_check(text: str) -> list[str]:
    """Reasons a PRD a run wrote cannot be published, empty when it can.

    The loop reads the frontmatter and the checkbox lines, so a proposal that
    cannot be read is not reviewable: the run would file a document its own
    contract cannot queue.
    """
    problems: list[str] = []
    meta = parse_frontmatter(text)
    if not meta:
        problems.append("no `---` frontmatter block at the top of the file")
    else:
        for key in ("feature", "base"):
            if not str(meta.get(key) or "").strip():
                problems.append(f"frontmatter is missing `{key}:`")
        surface = str(meta.get("surface") or "").strip()
        if not surface:
            problems.append(
                "frontmatter is missing `surface:` (one of "
                + ", ".join(SCOPE_SURFACES)
                + ")"
            )
        elif surface not in SCOPE_SURFACES:
            problems.append(
                f"surface `{surface}` is outside the desktop app; the loop queues "
                + ", ".join(SCOPE_SURFACES)
            )
    body = FRONTMATTER.sub("", text, count=1)
    if not HEADING.search(body):
        problems.append("no `# <Feature name>` heading")
    chunks = requirement_chunks(text)
    if not chunks:
        problems.append("no `- [ ] R1 — ...` requirement lines")
    runnable = 0
    for ident, _done, chunk in chunks:
        joined = "\n".join(chunk)
        # A blocked requirement cannot have a runnable gate yet: it waits on a
        # human. Requiring one would fail every PRD that is honest about it.
        if any("(blocked" in line for line in chunk):
            continue
        runnable += 1
        if "Gate:" not in joined:
            problems.append(f"{ident} has no `Gate:` command")
        if "Serves:" not in joined:
            problems.append(f"{ident} has no `Serves:` line")
    if chunks and not runnable:
        problems.append("every requirement is blocked; the PRD queues no work")
    return problems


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
                "surface": str(meta.get("surface") or ""),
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


def open_proposals(prefix: str) -> list[dict[str, object]]:
    """Open pull requests whose branch starts with <prefix>."""
    if not prefix:
        return []
    proc = subprocess.run(
        [
            "gh",
            "pr",
            "list",
            "--repo",
            UPSTREAM,
            "--state",
            "open",
            "--json",
            "number,headRefName,url",
            "--limit",
            "50",
        ],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        return []
    try:
        found = json.loads(proc.stdout or "[]")
    except json.JSONDecodeError:
        return []
    return [
        pr
        for pr in found
        if str(pr.get("headRefName", "")).startswith(prefix)
    ]


def contained(branch: str, base: str) -> bool:
    """True when <branch> is already an ancestor of <base>."""
    for ref in (f"origin/{branch}", branch):
        if git_ok("rev-parse", "--verify", "--quiet", f"{ref}^{{commit}}"):
            return git_ok("merge-base", "--is-ancestor", ref, f"origin/{base}")
    return False


def carryable(branch: str) -> bool:
    """True when a run can merge <branch> into a feature branch from some remote.

    A dependency does not have to be merged: `start-feature.sh` carries the
    branch itself. Only a dependency with no branch anywhere is a real wait.
    """
    for ref in (f"origin/{branch}", f"fork/{branch}", branch):
        if git_ok("rev-parse", "--verify", "--quiet", f"{ref}^{{commit}}"):
            return True
    return False


def dependency_blockers(
    feature: dict[str, object], features: list[dict[str, object]]
) -> list[str]:
    """Dependencies that are neither on the base, in main, nor carryable."""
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
        if carryable(branch):
            continue
        waiting.append(f"{dep} (branch {branch} is not on {base}, main, or the fork)")
    return waiting


# --------------------------------------------------------------------------
# selection


def choose(features: list[dict[str, object]]) -> dict[str, object]:
    """The one job this run owns.

    The run never waits for a pull request to merge: a feature with an open PR is
    skipped in favour of the next one, and when no feature is left the run
    proposes a new PRD instead of idling.
    """
    settings = config()

    # Only the desktop app is in scope. A PRD for another surface is never worked
    # and never published, whatever its checkboxes say, and one that cannot name
    # a surface fails closed.
    features = [
        feature
        for feature in features
        if str(feature.get("surface") or "") in SCOPE_SURFACES
    ]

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

    # 3. Nothing to build: research one gap and propose a PRD for review. One
    #    proposal at a time, so an unreviewed PRD cannot be re-proposed every run.
    prefix = settings["PRD_BRANCH_PREFIX"]
    waiting = open_proposals(prefix)
    if waiting:
        first = waiting[0]
        return {
            "job": "idle",
            "reason": "a PRD proposal is waiting for review",
            "pr": str(first.get("url", "")),
            "branch": str(first.get("headRefName", "")),
        }

    ref = backlog_ref(settings)
    if not ref:
        return {
            "job": "idle",
            "reason": "no ref carries docs/prd/; set BACKLOG_BRANCH in docs/autonomy/config.env",
        }
    return {
        "job": "propose",
        "reason": "no open requirement left, so propose one new PRD",
        "backlog": ref,
        "template": "docs/templates/prd.md",
        "branch_prefix": prefix,
        "prd_dir": PRD_DIR,
    }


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
        print(json.dumps(feature, indent=2))
        # Only `idle` is a skip. `propose` is work: the run researches and files
        # a PRD, so a fire with nothing to build still produces something.
        return 1 if feature.get("job") == "idle" else 0

    if command == "backlog-ref":
        ref = backlog_ref()
        if ref:
            print(ref)
            return 0
        return 1

    if command == "prd-check" and len(args) >= 2:
        path = Path(args[1])
        if not path.is_absolute():
            path = ROOT / path
        if not path.exists():
            print(f"prd-check: {path} does not exist", file=sys.stderr)
            return 2
        problems = prd_check(path.read_text())
        if problems:
            for problem in problems:
                print(f"prd-check: {problem}", file=sys.stderr)
            return 1
        print(f"prd-check: {path.name} is queueable")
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
