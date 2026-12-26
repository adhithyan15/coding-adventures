#!/usr/bin/env python3
"""Refuse a warehouse backup push that would run CI or publish something private.

Why this exists
===============

CI-S18 lets an agent back its shelves up to ``warehouse/...`` branches on
``origin`` while the Actions queue is saturated. That is only safe, and only
free, under two conditions this script checks before every backup push:

1. **No workflow runs.** For a ``push`` event GitHub reads the workflow files
   *in the pushed commit*, not the ones on ``main``. A shelf that edits a
   workflow could make its own backup push start jobs that hold repository
   secrets, before any review. So the check reads every workflow file at the
   commit being pushed and refuses if any of them would fire for the target
   branch.

2. **Nothing private is published.** The repository is public, and a pushed
   commit is effectively permanent. Every line the commit adds relative to
   ``origin/main`` is scanned for credential shapes, private keys, the local
   committer's e-mail address, and paths that only exist inside the agent's
   container.

The scan is a tripwire, not a review. Patterns miss things, so passing this
check is never a substitute for ``/security-review`` before a PR is opened
(CI-S18, "Durability").

How it is built
===============

The rules are pure functions over data: a mapping of workflow name to parsed
YAML, a branch name, and the added lines. Only ``main()`` touches git, the
filesystem or the process, and it passes what it read to the rules
(CLAUDE.md rules 16-17). The tests feed the rules data directly.

Usage::

    python3 code/scripts/warehouse_guard.py <commit> <target-branch>

Exit status: 0 safe to push, 1 refused (each reason on its own line),
2 usage error.
"""

from __future__ import annotations

import re
import subprocess
import sys
from collections.abc import Iterable, Mapping

import yaml

# ---------------------------------------------------------------------------
# Branch names
# ---------------------------------------------------------------------------

#: The only namespace a backup may be pushed to. A backup is never ``main``,
#: never a ``claude/...`` delivery branch, never anything a PR uses.
BACKUP_PREFIX = "warehouse/"

#: Branch names this guard accepts: ``warehouse/`` then ASCII letters, digits,
#: ``.``, ``_``, ``-`` and ``/``, with no empty or dot-led component. Stricter
#: than git's own rules on purpose: the name ends up in a shell history and a
#: URL, and nothing here needs more.
_SAFE_BRANCH = re.compile(r"^warehouse/[A-Za-z0-9_][A-Za-z0-9._-]*(?:/[A-Za-z0-9_][A-Za-z0-9._-]*)*$")


def branch_problems(branch: str) -> list[str]:
    """Reasons ``branch`` is not an acceptable backup target; empty if it is."""
    if not branch.startswith(BACKUP_PREFIX):
        return [f"'{branch}' is not under {BACKUP_PREFIX}; backups go nowhere else"]
    if not _SAFE_BRANCH.match(branch) or ".." in branch or branch.endswith((".lock", ".")):
        return [f"'{branch}' is not a plain warehouse branch name"]
    return []


# ---------------------------------------------------------------------------
# Workflow triggers
# ---------------------------------------------------------------------------


def github_glob_matches(pattern: str, name: str) -> bool:
    """GitHub's branch filter glob: ``*`` stops at ``/``, ``**`` does not.

    Also ``?`` (one character, not ``/``), ``+`` (one or more of the preceding
    character) and ``[...]`` classes, as GitHub documents. A leading ``!``
    negation is handled by the caller, which sees the whole list.

    | pattern       | ``warehouse/a`` | ``warehouse/a/b`` |
    |---------------|-----------------|-------------------|
    | ``main``      | no              | no                |
    | ``*``         | no              | no                |
    | ``**``        | yes             | yes               |
    | ``warehouse/*``| yes            | no                |
    """
    out = ""
    i = 0
    while i < len(pattern):
        char = pattern[i]
        if pattern.startswith("**", i):
            out += ".*"
            i += 2
            continue
        if char == "*":
            out += "[^/]*"
        elif char == "?":
            out += "[^/]"
        elif char == "+":
            out += "+"
        elif char == "[":
            end = pattern.find("]", i)
            if end == -1:
                out += re.escape(char)
            else:
                out += pattern[i : end + 1]
                i = end + 1
                continue
        else:
            out += re.escape(char)
        i += 1
    try:
        return re.fullmatch(out, name) is not None
    except re.error:
        # A pattern GitHub would reject cannot be reasoned about; assume the
        # worst so the guard refuses rather than passes.
        return True


def _filter_matches(patterns: Iterable[str], branch: str) -> bool:
    """Apply a ``branches:`` list, with GitHub's ``!`` negations, in order."""
    matched = False
    for pattern in patterns:
        if pattern.startswith("!"):
            if github_glob_matches(pattern[1:], branch):
                matched = False
        elif github_glob_matches(pattern, branch):
            matched = True
    return matched


def _triggers(document: object) -> dict[str, object]:
    """The ``on:`` block of a parsed workflow, normalized to a mapping.

    YAML 1.1 reads the bare key ``on`` as the boolean ``True``, which is what
    PyYAML returns, so both keys are looked up.
    """
    if not isinstance(document, Mapping):
        return {}
    on = document.get(True, document.get("on"))
    if isinstance(on, str):
        return {on: None}
    if isinstance(on, list):
        return {str(event): None for event in on}
    if isinstance(on, Mapping):
        return {str(event): config for event, config in on.items()}
    return {}


#: Events a branch backup can cause without any ``branches`` filter applying.
#: ``create`` fires when the branch is first pushed, ``delete`` when a backup
#: is removed. ``workflow_run`` would chain off a run this push started.
_BRANCH_LIFECYCLE_EVENTS = ("create", "delete", "workflow_run")


def workflow_problems(workflows: Mapping[str, object], branch: str) -> list[str]:
    """Reasons a push of ``branch`` would start a workflow; empty if none would."""
    problems: list[str] = []
    for name in sorted(workflows):
        document = workflows[name]
        if document is None or not isinstance(document, Mapping):
            problems.append(f"{name}: cannot be read as a workflow, so its triggers are unknown")
            continue
        triggers = _triggers(document)
        for event in _BRANCH_LIFECYCLE_EVENTS:
            if event in triggers:
                problems.append(f"{name}: runs on '{event}', which a backup branch can cause")
        if "push" not in triggers:
            continue
        config = triggers["push"]
        if config is None:
            problems.append(f"{name}: runs on every push")
            continue
        if not isinstance(config, Mapping):
            problems.append(f"{name}: has a push trigger this guard cannot read")
            continue
        branches = config.get("branches")
        ignored = config.get("branches-ignore")
        tags = config.get("tags")
        tags_ignored = config.get("tags-ignore")
        if branches is None and ignored is None:
            # Only a tag filter keeps a push trigger off branches entirely.
            if tags is None and tags_ignored is None:
                problems.append(f"{name}: runs on a push to any branch")
            continue
        if branches is not None:
            patterns = [str(pattern) for pattern in (branches if isinstance(branches, list) else [branches])]
            if _filter_matches(patterns, branch):
                problems.append(f"{name}: its push filter {patterns} matches '{branch}'")
        else:
            patterns = [str(pattern) for pattern in (ignored if isinstance(ignored, list) else [ignored])]
            if not _filter_matches(patterns, branch):
                problems.append(f"{name}: its branches-ignore filter {patterns} does not exclude '{branch}'")
    return problems


# ---------------------------------------------------------------------------
# Private content
# ---------------------------------------------------------------------------

#: Credential and secret shapes. Each row is (what it is, pattern). Broad
#: enough to catch the common providers, narrow enough that this repository's
#: own documentation about secrets does not trip it.
SECRET_PATTERNS: tuple[tuple[str, re.Pattern[str]], ...] = (
    ("a GitHub token", re.compile(r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{30,}\b|\bgithub_pat_[A-Za-z0-9_]{40,}\b")),
    ("an AWS access key id", re.compile(r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b")),
    ("a private key", re.compile(r"-----BEGIN (?:[A-Z]+ )?PRIVATE KEY-----")),
    ("a Slack token", re.compile(r"\bxox[abposr]-[A-Za-z0-9-]{10,}\b")),
    ("an Anthropic or OpenAI key", re.compile(r"\bsk-(?:ant-)?[A-Za-z0-9_-]{32,}\b")),
    ("a Google API key", re.compile(r"\bAIza[0-9A-Za-z_-]{35}\b")),
    ("a JSON web token", re.compile(r"\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}")),
    ("a credential in a URL", re.compile(r"https?://[^/\s:@]+:[^/\s@]{6,}@")),
)

#: Paths that exist only inside an agent's container. Publishing one leaks how
#: the session is set up and is never meaningful to a reader.
#: Each is split in two so that this file, which a backup push of its own
#: shelf scans, does not contain the strings it looks for.
CONTAINER_PATHS: tuple[str, ...] = ("/root/" + ".ccr", "/root/" + ".claude", "/tmp/" + "claude-")


def content_problems(added_lines: Iterable[str], private_strings: Iterable[str] = ()) -> list[str]:
    """Reasons the added lines must not be published; empty if none.

    ``private_strings`` are exact strings that must never appear, such as the
    local committer's e-mail address. Matching is case-insensitive for them.
    The reason names the line number within the added lines and what matched,
    never the matched text itself, so the report does not leak it either.
    """
    privates = [value.lower() for value in private_strings if value]
    problems: list[str] = []
    for number, line in enumerate(added_lines, start=1):
        for label, pattern in SECRET_PATTERNS:
            if pattern.search(line):
                problems.append(f"added line {number}: looks like {label}")
        lowered = line.lower()
        for value in privates:
            if value in lowered:
                problems.append(f"added line {number}: contains a private value (the committer's e-mail or a listed string)")
        for path in CONTAINER_PATHS:
            if path in line:
                problems.append(f"added line {number}: contains a container-only path ({path})")
    return problems


# ---------------------------------------------------------------------------
# The process boundary
# ---------------------------------------------------------------------------


def _git(*args: str, cwd: str | None = None) -> str:
    """Run git with argv (never a shell) and return stdout.

    Output is decoded leniently: a diff can carry bytes that are not UTF-8
    (removing such a byte is a diff line too), and a replaced byte cannot
    hide a credential, which is ASCII.
    """
    return subprocess.run(
        ["git", *args], check=True, capture_output=True, encoding="utf-8", errors="replace", cwd=cwd
    ).stdout


def _workflows_at(commit: str) -> dict[str, object]:
    names = _git("ls-tree", "--name-only", commit, "--", ".github/workflows/").split("\n")
    workflows: dict[str, object] = {}
    for name in names:
        if not name.endswith((".yml", ".yaml")):
            continue
        try:
            workflows[name] = yaml.safe_load(_git("show", f"{commit}:{name}"))
        except yaml.YAMLError:
            workflows[name] = None
    return workflows


#: Git's empty tree. A commit that shares no history with the base (the
#: ledger backup is a root commit of its own) is compared against nothing, so
#: every line it holds counts as added.
EMPTY_TREE = "4b825dc642cb6eb9a060e54bf8d69288fbee4904"


def _added_lines(commit: str, base: str, cwd: str | None = None) -> list[str]:
    shared = subprocess.run(["git", "merge-base", base, commit], capture_output=True, text=True, check=False, cwd=cwd)
    since = shared.stdout.strip() if shared.returncode == 0 else EMPTY_TREE
    diff = _git("diff", "--no-color", "--no-ext-diff", since, commit, cwd=cwd)
    return [line[1:] for line in diff.split("\n") if line.startswith("+") and not line.startswith("+++")]


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print("usage: warehouse_guard.py <commit> <target-branch>", file=sys.stderr)
        return 2
    commit, branch = argv
    problems = branch_problems(branch)
    try:
        full = _git("rev-parse", "--verify", "--end-of-options", f"{commit}^{{commit}}").strip()
        # Unset is fine (git exits 1): there is then no address to look for.
        email = subprocess.run(["git", "config", "user.email"], capture_output=True, text=True, check=False).stdout.strip()
    except subprocess.CalledProcessError as error:
        print(f"warehouse_guard: {error.stderr.strip() or error}", file=sys.stderr)
        return 2
    problems += workflow_problems(_workflows_at(full), branch)
    problems += content_problems(_added_lines(full, "origin/main"), [email])
    for problem in problems:
        print(f"warehouse_guard: {problem}", file=sys.stderr)
    if problems:
        return 1
    print(f"warehouse_guard: {full[:10]} may be backed up to {branch}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
