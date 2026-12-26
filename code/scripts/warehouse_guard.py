#!/usr/bin/env python3
"""Refuse a warehouse backup push that would run CI or publish something private.

Why this exists
===============

The warehouse pattern (CI-S19, #23728) lets an agent back its shelves up to
``warehouse/...`` branches on ``origin`` while the Actions queue is saturated.
Only the CI gate is waived: a backup is pushed only after a passed
``/security-review`` of exactly the commits it publishes. It is then safe, and
free, only under two further conditions this script checks before every
backup push:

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
check is never a substitute for ``/security-review`` before ANY push, a
backup push included. Run the review first, then this guard.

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
from collections import Counter
from collections.abc import Iterable, Mapping
from pathlib import Path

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


#: GitHub filter characters whose meaning this guard does not model exactly.
#: GitHub documents ``?`` as "zero or one of the preceding character" and lets
#: ``\\`` escape a special character; ``+`` and ``[...]`` have their own rules.
#: Rather than re-implement them, a pattern holding any of these is treated as
#: matching unless its literal start already rules the branch out.
_UNMODELLED = set("?+[]\\")


def github_glob_matches(pattern: str, name: str) -> bool:
    """Whether a GitHub branch filter pattern may match ``name``.

    Exact for literal text, ``*`` (stops at ``/``) and ``**`` (does not). For
    any other special character it errs toward True (fail closed): the guard
    may refuse a push GitHub would not run, never the reverse.

    | pattern          | ``warehouse/a`` | ``warehouse/a/b`` |
    |------------------|-----------------|-------------------|
    | ``main``         | no              | no                |
    | ``*``            | no              | no                |
    | ``**``           | yes             | yes               |
    | ``warehouse/*``  | yes             | no                |
    | ``main?``        | no (``main`` rules it out) | no     |
    | ``w?arehouse/**``| yes (cannot rule it out)   | yes    |
    """
    return glob_match(pattern, name) is not False


def glob_match(pattern: str, name: str) -> bool | None:
    """Whether a GitHub branch pattern matches ``name``: True, False or None.

    None means "unknown": the pattern uses syntax this guard does not model
    and its certain literal start does not rule ``name`` out. Each caller
    resolves unknown to whichever answer is SAFE where it stands, which is
    not always "matches": inside a ``!`` negation or a ``branches-ignore``
    list a match lets a push through, so there unknown must count as "does
    not match" (review round 3).
    """
    first_special = next((i for i, char in enumerate(pattern) if char in _UNMODELLED or char == "*"), len(pattern))
    if any(char in _UNMODELLED for char in pattern):
        # Only the literal text before the first special character is certain,
        # and `?` makes the character BEFORE it optional, so that character
        # is not certain either: `warehousex?` may match `warehouse`. (`+`
        # needs at least one, so the character before it stays certain.)
        certain = first_special - 1 if first_special < len(pattern) and pattern[first_special] == "?" else first_special
        return None if name.startswith(pattern[: max(certain, 0)]) else False
    out = ""
    i = 0
    while i < len(pattern):
        if pattern.startswith("**", i):
            out += ".*"
            i += 2
            continue
        out += "[^/]*" if pattern[i] == "*" else re.escape(pattern[i])
        i += 1
    return re.fullmatch(out, name) is not None


def _filter_may_match(patterns: Iterable[str], branch: str) -> bool:
    """Whether a ``branches:`` list (``!`` negations in order) MAY select ``branch``.

    Unknown counts as a match for an including pattern, and as NOT a match
    for a negation, so an unmodelled pattern can never clear a selection.
    """
    matched = False
    for pattern in patterns:
        if pattern.startswith("!"):
            if glob_match(pattern[1:], branch) is True:
                matched = False
        elif glob_match(pattern, branch) is not False:
            matched = True
    return matched


def _filter_surely_matches(patterns: Iterable[str], branch: str) -> bool:
    """Whether a ``branches-ignore:`` list CERTAINLY selects (so ignores) ``branch``.

    The mirror image of ``_filter_may_match``: here a match is what lets the
    push through, so unknown counts as no match for an ignoring pattern and as
    a match for a ``!`` re-inclusion.
    """
    matched = False
    for pattern in patterns:
        if pattern.startswith("!"):
            if glob_match(pattern[1:], branch) is not False:
                matched = False
        elif glob_match(pattern, branch) is True:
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
#: is removed. ``workflow_run`` would chain off a run this push started, and
#: ``check_suite``, ``check_run`` and ``status`` fire on activity that a pushed
#: commit can attract. GitHub reads several of these from the DEFAULT branch's
#: workflow files, so ``main()`` checks those too (see
#: ``lifecycle_problems``).
_BRANCH_LIFECYCLE_EVENTS = ("create", "delete", "workflow_run", "check_suite", "check_run", "status")


def lifecycle_problems(workflows: Mapping[str, object]) -> list[str]:
    """Workflows that a branch's creation, deletion or checks would start.

    Applied to the default branch's workflows, which is where GitHub reads
    these events from, whatever the pushed commit contains.
    """
    problems: list[str] = []
    for name in sorted(workflows):
        triggers = _triggers(workflows[name])
        for event in _BRANCH_LIFECYCLE_EVENTS:
            if event in triggers:
                problems.append(f"{name} (default branch): runs on '{event}', which a backup branch can cause")
    return problems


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
            if _filter_may_match(patterns, branch):
                problems.append(f"{name}: its push filter {patterns} matches '{branch}'")
        else:
            patterns = [str(pattern) for pattern in (ignored if isinstance(ignored, list) else [ignored])]
            if not _filter_surely_matches(patterns, branch):
                problems.append(f"{name}: its branches-ignore filter {patterns} does not exclude '{branch}'")
    return problems


# ---------------------------------------------------------------------------
# Private content
# ---------------------------------------------------------------------------

#: Credential and secret shapes. Each row is (what it is, pattern). Broad
#: enough to catch the common providers, narrow enough that this repository's
#: own documentation about secrets does not trip it.
#: Distinctive prefixes match anywhere, even glued to a word (``xghp_...``),
#: because a token pasted into an identifier is still a token. Only the AWS
#: and crates.io shapes, whose prefixes are short enough to occur inside
#: ordinary words, keep a word-boundary guard.
SECRET_PATTERNS: tuple[tuple[str, re.Pattern[str]], ...] = (
    ("a GitHub token", re.compile(r"(?:(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{40,})")),
    ("an AWS access key id", re.compile(r"(?<![A-Za-z0-9])(?:AKIA|ASIA)[0-9A-Z]{16}(?![A-Za-z0-9])")),
    ("a private key", re.compile(r"-----BEGIN [A-Z ]*PRIVATE KEY(?: BLOCK)?-----")),
    ("a Slack token", re.compile(r"xox[abposr]-[A-Za-z0-9-]{10,}")),
    ("an Anthropic or OpenAI key", re.compile(r"sk-(?:ant-)?[A-Za-z0-9_-]{32,}")),
    ("a Google API key", re.compile(r"AIza[0-9A-Za-z_-]{35}")),
    ("a JSON web token", re.compile(r"eyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}")),
    ("a credential in a URL", re.compile(r"(?<![a-z0-9+.-])[a-z][a-z0-9+.-]{0,31}://[^/\s:@]{1,256}:[^/\s@]{6,256}@", re.IGNORECASE)),
    ("an npm token", re.compile(r"npm_[A-Za-z0-9]{36}")),
    ("a PyPI token", re.compile(r"pypi-AgE[A-Za-z0-9_-]{50,}")),
    ("a RubyGems key", re.compile(r"rubygems_[0-9a-f]{48}")),
    ("a crates.io token", re.compile(r"(?<![A-Za-z0-9])cio[A-Za-z0-9]{32}(?![A-Za-z0-9])")),
    ("a Stripe live key", re.compile(r"(?:sk|rk)_live_[A-Za-z0-9]{16,}")),
    ("a Hugging Face token", re.compile(r"hf_[A-Za-z0-9]{30,}")),
)

#: File names that hold keys or credentials whatever their bytes look like.
#: Binary key stores cannot be pattern-matched, so their names are refused.
SECRET_FILE_SUFFIXES: tuple[str, ...] = (".p12", ".pfx", ".jks", ".keystore", ".kdbx", ".ppk")
SECRET_FILE_NAMES: frozenset[str] = frozenset(
    {"id_rsa", "id_dsa", "id_ecdsa", "id_ed25519", ".npmrc", ".pypirc", ".netrc", ".env", "credentials.json"}
)


def path_problems(paths: Iterable[str], private_strings: Iterable[str] = ()) -> list[str]:
    """Changed files whose names hold keys, or that leak a secret themselves.

    A file name is published like a line of content, so it gets the same
    content scan (a name can be a token, or a container path).
    """
    names = list(paths)
    problems = [f"a file name {problem}" for problem in content_problems(names, private_strings)]
    for path in names:
        base = path.rsplit("/", 1)[-1]
        lowered = base.lower()
        if lowered in SECRET_FILE_NAMES or lowered.startswith(".env.") or lowered.endswith(SECRET_FILE_SUFFIXES):
            problems.append(f"adds or changes {path!r}, a file name that holds keys or credentials")
    return problems


def added_lines_from_patch(patch: str) -> list[str]:
    """Every added line of a unified diff, header lines excluded exactly.

    A file header (``--- a/x``, ``+++ b/x``) appears only between a
    ``diff --git`` line and the first ``@@`` hunk of that file. Inside a hunk a
    line starting ``+++`` is content (an added line that begins ``++``), so a
    plain "skip lines starting +++" filter would hide it.
    """
    added: list[str] = []
    in_hunk = False
    for line in patch.split("\n"):
        if line.startswith(("diff --git ", "diff --cc ", "diff --combined ")):
            in_hunk = False
        elif line.startswith("@@"):
            in_hunk = True
        elif in_hunk and line.startswith("+"):
            added.append(line[1:])
    return added


#: Paths that exist only inside an agent's container. Publishing one leaks how
#: the session is set up and is never meaningful to a reader.
#: Each is split in two so that this file, which a backup push of its own
#: shelf scans, does not contain the strings it looks for.
CONTAINER_PATHS: tuple[str, ...] = ("/root/" + ".ccr", "/root/" + ".claude", "/tmp/" + "claude-")


def is_private_address(address: str) -> bool:
    """Whether a committer address is worth keeping out of published text.

    A no-reply address exists to be published: GitHub's
    ``<id>+<name>@users.noreply.github.com`` and the ``noreply@...`` address
    an automated committer signs with appear in every attribution line, so
    treating them as private would refuse every commit.
    """
    local, _, domain = address.strip().lower().rpartition("@")
    if not local or not domain:
        return False
    return not (local.startswith("noreply") or local.endswith("noreply") or domain.endswith("users.noreply.github.com"))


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
    # --no-replace-objects: `git replace` can make every reading command show
    # one object while `git push` sends the original. Read what is sent.
    return subprocess.run(
        ["git", "--no-replace-objects", *args], check=True, capture_output=True, encoding="utf-8", errors="replace", cwd=cwd
    ).stdout


def _workflows_at(commit: str, cwd: str | None = None) -> tuple[dict[str, object], list[str]]:
    """The workflow files at ``commit``, parsed, and problems reading them.

    ``ls-tree -z`` gives each path byte for byte. Without ``-z`` git quotes a
    name that is non-ASCII or holds a quote, and the quoted name no longer
    ends in ``.yml``, so the file would be skipped: the exact file this guard
    exists to read. Only regular files are workflows GitHub runs; a link or
    other entry is refused because its contents cannot be judged.
    """
    workflows: dict[str, object] = {}
    problems: list[str] = []
    # A `.github` or `.github/workflows` that is a link (or a submodule) lists
    # as empty below, which would read as "no workflows". Refuse it instead.
    for directory in (".github", ".github/workflows"):
        entry = _git("ls-tree", "-z", "--full-tree", commit, "--", directory, cwd=cwd).split("\0")[0]
        if entry and not entry.startswith("040000 tree "):
            problems.append(f"{directory!r} is not a directory (mode {entry.split(' ')[0]}), so its workflows cannot be read")
    listing = _git("ls-tree", "-z", "--full-tree", commit, "--", ".github/workflows/", cwd=cwd)
    for entry in listing.split("\0"):
        if not entry:
            continue
        meta, _, path = entry.partition("\t")
        mode, kind, blob = meta.split(" ")
        if kind == "tree":
            continue  # GitHub reads no subdirectory of .github/workflows
        if not path.lower().endswith((".yml", ".yaml")):
            continue
        if kind != "blob" or mode not in ("100644", "100755"):
            problems.append(f"{path!r}: a workflow entry that is not a regular file (mode {mode})")
            continue
        try:
            workflows[path] = yaml.safe_load(_git("cat-file", "blob", blob, cwd=cwd))
        except yaml.YAMLError:
            workflows[path] = None
    return workflows, problems


def _commits_to_publish(commit: str, cwd: str | None = None) -> list[str]:
    """Every commit the push would make public: reachable, not yet on origin.

    A push uploads each commit, not just the final tree. A secret added in one
    commit and removed in the next is published all the same, so every one is
    scanned.
    """
    return [line for line in _git("rev-list", commit, "--not", "--remotes=origin", cwd=cwd).split("\n") if line]


#: Plumbing only. Porcelain ``git diff`` reads user configuration: with
#: ``color.ui=always`` every patch line starts with an escape code, so no hunk
#: is recognised and nothing is scanned; ``diff.relative=true`` run from a
#: subdirectory drops every change outside it. ``diff-tree`` ignores both.
#: ``-r`` lists files, not just their top-level directories.
_PATCH = ("-r", "--no-commit-id", "--text", "--no-renames", "--no-ext-diff", "--no-textconv")


def _against(parent: str | None, commit: str, cwd: str | None) -> tuple[Counter[str], Counter[str]]:
    """The lines ``commit`` adds and the paths it changes, relative to ``parent``.

    ``parent`` None means a root commit, diffed against nothing (``--root``).
    """
    revisions = ["--root", commit] if parent is None else [parent, commit]
    patch = _git("diff-tree", "-p", *_PATCH, *revisions, "--", cwd=cwd)
    names = [name for name in _git("diff-tree", "--name-only", "-z", *_PATCH, *revisions, "--", cwd=cwd).split("\0") if name]
    # Fail closed: a change git names but whose patch we could not read (a
    # file header missing) must not count as "adds nothing".
    if names and not any(line.startswith("diff --git ") for line in patch.split("\n")):
        raise RuntimeError(f"warehouse_guard: could not read the patch of {commit[:10]}; refusing")
    return Counter(added_lines_from_patch(patch)), Counter(names)


def _commit_content(commit: str, cwd: str | None = None) -> tuple[list[str], list[str], str]:
    """One commit's added lines, changed paths and message.

    ``--text`` makes git print binary and ``-diff`` files as text, so neither a
    NUL byte nor a ``.gitattributes`` line can hide a file from the scan.

    A merge is diffed against EVERY parent, and only what it adds relative to
    all of them counts: the lines its resolution introduced. A line that one
    parent already has is that parent's content, and each parent is either
    already on origin (public) or in the same push, where it is scanned as a
    commit of its own. Diffing a merge of main against the branch parent alone
    would count all of main as new and refuse every refresh, since main itself
    carries test fixtures that look like credentials.

    This used ``diff-tree -m --first-parent`` until git 2.43 was found to
    ignore ``--first-parent`` there and diff against every parent separately,
    which is the over-refusal described above.
    """
    parents: list[str | None] = list(_git("rev-list", "--parents", "-n", "1", commit, cwd=cwd).split()[1:]) or [None]
    lines, names = _against(parents[0], commit, cwd)
    for parent in parents[1:]:
        other_lines, other_names = _against(parent, commit, cwd)
        lines &= other_lines
        names &= other_names
    added = list(lines.elements())
    # The raw commit object: every header (author and committer names and
    # addresses, any extra header) and the message, as the bytes the push
    # sends, not re-encoded by i18n.logOutputEncoding.
    message = _git("cat-file", "commit", commit, cwd=cwd)
    return added, sorted(names), message


#: Every C0 and C1 control character, replaced before a report line is
#: printed: workflow names and patterns come from the pushed commit.
_CONTROL = re.compile(r"[\x00-\x1f\x7f-\x9f]")


def check(commit: str, branch: str, private_strings: Iterable[str] = (), cwd: str | None = None) -> list[str]:
    """Every reason a push of ``commit`` to ``branch`` must not happen."""
    problems = branch_problems(branch)
    # A grafts file rewrites ancestry for every reading command, so a commit
    # grafted onto origin/main would look already published. Refuse rather
    # than reason about it (`--no-replace-objects` does not cover grafts).
    grafts = _git("rev-parse", "--git-path", "info/grafts", cwd=cwd).strip()
    if Path(cwd or ".", grafts).exists():
        problems.append(f"{grafts} exists: grafted history cannot be checked")
    workflows, listing_problems = _workflows_at(commit, cwd)
    problems += listing_problems + workflow_problems(workflows, branch)
    try:
        default_workflows, default_listing = _workflows_at("refs/remotes/origin/main", cwd)
    except subprocess.CalledProcessError:
        problems.append("origin/main is not available, so the default branch's workflows cannot be checked")
    else:
        problems += default_listing + lifecycle_problems(default_workflows)
    privates = list(private_strings)
    for each in _commits_to_publish(commit, cwd):
        lines, paths, message = _commit_content(each, cwd)
        found = content_problems(lines, privates) + path_problems(paths, privates)
        found += [f"its header or message {problem}" for problem in content_problems(message.split("\n"), privates)]
        problems += [f"commit {each[:10]}: {problem}" for problem in found]
    return problems


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print("usage: warehouse_guard.py <commit> <target-branch>", file=sys.stderr)
        return 2
    commit, branch = argv
    try:
        full = _git("rev-parse", "--verify", "--end-of-options", f"{commit}^{{commit}}").strip()
    except subprocess.CalledProcessError as error:
        print(f"warehouse_guard: {_CONTROL.sub('?', error.stderr.strip() or str(error))}", file=sys.stderr)
        return 2
    # Unset is fine (git exits 1): there is then no address to look for.
    email = subprocess.run(["git", "config", "user.email"], capture_output=True, text=True, check=False).stdout.strip()
    problems = check(full, branch, [email] if is_private_address(email) else [])
    for problem in problems:
        print(f"warehouse_guard: {_CONTROL.sub('?', problem)}", file=sys.stderr)
    if problems:
        return 1
    # Print the full id: push exactly this commit, not a branch name that
    # could have moved since the check.
    print(f"warehouse_guard: {full} may be backed up to {branch}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
