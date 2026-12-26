#!/usr/bin/env python3
"""Warehouse finished work until CI has room (spec CI-S19).

The idea, in one picture
========================

GitHub Actions on the free plan is one small pool of runners shared by every
person and every agent. A pull request starts many runs; a plain branch push
starts none. So finished work waits in a *warehouse*::

    commit -> push branch (free) -> ... wait ... -> open PR (costs runners)
              \\______ "warehoused" ______/         \\___ "released" ___/

Think of a bakery with one oven. You may mix as many doughs as you like and
keep them in the fridge (branches); a dough goes into the oven (CI) only when
there is a free shelf, and the oldest dough goes first (FIFO).

Commands
========

``status``       how deep the queue is
``can-release``  exit 0 if one release is allowed now, 1 if not
``list``         the warehoused branches and whether each may be released
``next``         the branch FIFO picks
``release``      open the PR for one branch and enable squash auto-merge

A branch opts in with a ``Warehouse-Title`` trailer; without one it is work
in progress and is left alone (``list --all`` still shows it).

There is no state file. Git and the GitHub API are the ledger (CI-S19 section
3), so a new container, or a different agent, sees exactly the same warehouse.

Shape of the code
=================

The decisions live in plain functions and a :class:`Warehouse` that talk to
three narrow interfaces, :class:`GitHubApi`, :class:`Git` and :class:`Clock`.
Only :func:`main` builds the real ones (``gh``, ``git``, the system clock), so
tests hand in small in-memory fakes and nothing is ever monkey patched.

Branch names and commit messages are **untrusted input**: anyone who can push
a branch chooses them. They travel only as separate argv elements (or JSON on
stdin), never through a shell, and names that git itself would reject are
refused.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from collections.abc import Callable, Iterable, Sequence
from dataclasses import dataclass
from datetime import datetime, timezone
from typing import Protocol, TextIO
from urllib.parse import quote

# ---------------------------------------------------------------------------
# Constants (CI-S19 section 2 and section 6)
# ---------------------------------------------------------------------------

REPO = "adhithyan15/coding-adventures"

#: "Room" means at most this many queued runs. The owner's rule: CI never drops
#: below about 50, so anything under 50 is room.
MAX_QUEUED = 49

#: A run queued longer than a day is a zombie: it holds no runner.
ZOMBIE_AFTER_MIN = 24 * 60

#: How much short of "the full elapsed time" still counts as back pressure.
BACK_PRESSURE_TOLERANCE_MIN = 2.0

#: The queue listing is paged, newest first, so zombies sit on the last pages.
#: GitHub serves at most 1000 results for a filtered run listing.
MAX_RUN_PAGES = 10

#: GitHub rejects a pull request body longer than this many characters.
MAX_BODY_CHARS = 65536

MAIN_BRANCH = "main"
MAIN_REF = "refs/remotes/origin/main"
REMOTE_PREFIX = "refs/remotes/origin/"
DEFAULT_PREFIX = "claude/"


class CommandError(Exception):
    """A ``git`` or ``gh`` call failed, or answered something unreadable."""


class Refusal(Exception):
    """``release`` will not do what was asked; the message says why."""


# ---------------------------------------------------------------------------
# Data
# ---------------------------------------------------------------------------


@dataclass(frozen=True)
class Commit:
    """One commit, as much of it as the warehouse cares about.

    ``trailers`` is git's own reading of the message (the output of
    ``git interpret-trailers --parse``), so we never re-implement its rules.
    """

    sha: str
    author_time: int  # seconds since the epoch; survives a rebase
    commit_time: int  # reset by every rebase, so never used for FIFO
    message: str
    trailers: str = ""
    is_merge: bool = False


@dataclass(frozen=True)
class PullRequest:
    number: int
    state: str  # "open" or "closed"
    merged: bool
    base: str  # the branch it merges into
    head_ref: str
    head_sha: str

    @property
    def reached_main(self) -> bool:
        """Merged, *and* into main: a PR merged into a feature branch is not."""
        return self.merged and self.base == MAIN_BRANCH


# ---------------------------------------------------------------------------
# Narrow interfaces (what the logic needs, and nothing more)
# ---------------------------------------------------------------------------


class GitHubApi(Protocol):
    def queued_runs(self) -> tuple[int, list[datetime]]:
        """(total queued runs, creation times of the ones listed)."""

    def running_count(self) -> int: ...

    def unfinished_runs(self, head_sha: str) -> int: ...

    def pull(self, number: int) -> PullRequest | None: ...

    def pulls_for_head(self, branch: str) -> list[PullRequest]:
        """Every PR, open or closed, whose head is ``branch``."""

    def pulls_with_commit(self, sha: str) -> list[PullRequest]: ...

    def create_pull(self, *, head: str, title: str, body: str) -> int: ...

    def enable_auto_merge(self, number: int) -> None: ...


class Git(Protocol):
    def fetch(self) -> None: ...

    def is_valid_branch(self, name: str) -> bool: ...

    def tips(self, prefix: str) -> dict[str, str]:
        """Each branch on origin under ``prefix``, with its tip commit id."""

    def commits(self, branch: str, exclude: str | None = None) -> list[Commit]:
        """Commits on origin/``branch`` not on main (nor on ``exclude``),
        parents before children."""

    def has_commit(self, sha: str) -> bool: ...

    def is_ancestor(self, ancestor: str, descendant: str) -> bool: ...


class Clock(Protocol):
    def now(self) -> datetime: ...


# ---------------------------------------------------------------------------
# Trailers (CI-S19 W2)
# ---------------------------------------------------------------------------

KNOWN_KEYS = ("title", "after", "base", "closes")

#: A line that *looks* like one of our trailers, wherever it is in a message.
_WAREHOUSE_LINE = re.compile(
    r"^Warehouse-(Title|After|Base|Closes)[ \t]*:[ \t]*(.*)$", re.IGNORECASE
)
_SHA = re.compile(r"^[0-9a-f]{40}(?:[0-9a-f]{24})?$")
_PR_REFERENCE = re.compile(r"^#([0-9]{1,9})$")


@dataclass(frozen=True)
class Metadata:
    """What a warehoused branch says about itself."""

    title: str | None = None
    after: tuple[str, ...] = ()
    base: str | None = None
    closes: tuple[str, ...] = ()
    misplaced: tuple[str, ...] = ()  # Warehouse- lines git did not read


def parse_trailer_lines(text: str) -> list[tuple[str, str]]:
    """Turn ``Warehouse-Key: value`` lines into ``(key, value)`` pairs.

    ``text`` is git's ``--parse`` output, one trailer per line. Keys other
    than ours (``Co-Authored-By`` and friends) are skipped.
    """
    pairs = []
    for line in text.splitlines():
        found = _WAREHOUSE_LINE.match(line)
        if found:
            pairs.append((found[1].lower(), found[2].strip()))
    return pairs


def read_metadata(commits: Sequence[Commit]) -> Metadata:
    """Combine the trailers of ``commits`` (oldest first).

    ========  =====================================================
    key       rule
    ========  =====================================================
    After     repeatable: every value from every commit accumulates
    Title     a later commit wins
    Base      a later commit wins; ``none`` clears it
    Closes    a later commit wins (all its lines)
    ========  =====================================================

    So a branch corrects itself with one more commit, never by rewriting
    history.
    """
    single: dict[str, list[str]] = {}
    after: list[str] = []
    seen: set[tuple[str, str]] = set()
    candidates: list[tuple[str, str, str]] = []  # (key, value, line)
    for commit in commits:
        this_commit: dict[str, list[str]] = {}
        for key, value in parse_trailer_lines(commit.trailers):
            seen.add((key, value))
            if key == "after":
                if value not in after:
                    after.append(value)
            else:
                this_commit.setdefault(key, []).append(value)
        single.update(this_commit)
        for line in commit.message.splitlines():
            found = _WAREHOUSE_LINE.match(line)
            if found:
                candidates.append((found[1].lower(), found[2].strip(), line))

    # A line written outside the last paragraph is silently ignored by git.
    # That could drop an After and release a known failure, so report it
    # unless some commit states the same thing properly.
    misplaced = tuple(
        line for key, value, line in candidates if (key, value) not in seen
    )

    base = single.get("base", [None])[-1]
    if base is not None and base.lower() == "none":
        base = None
    return Metadata(
        title=single.get("title", [""])[-1] or None,
        after=tuple(after),
        base=base,
        closes=tuple(single.get("closes", [])),
        misplaced=misplaced,
    )


def read_metadata_base(commits: Sequence[Commit]) -> tuple[str, str] | None:
    """The last ``Warehouse-Base`` as written (``none`` included), and the
    id of the commit that says it."""
    values = [
        (value, commit.sha)
        for commit in commits
        for key, value in parse_trailer_lines(commit.trailers)
        if key == "base"
    ]
    return values[-1] if values else None


def strip_warehouse_trailers(commit: Commit) -> str:
    """The commit message without its ``Warehouse-*`` trailer lines.

    Only the last paragraph is touched (that is where trailers live), and only
    if git found one of ours there, so prose about the convention survives.
    A folded trailer's indented continuation lines go with it.
    """
    message = commit.message.strip("\n")
    if not parse_trailer_lines(commit.trailers):
        return message
    head, gap, block = message.rpartition("\n\n")
    kept: list[str] = []
    dropping = False
    for line in block.split("\n"):
        if _WAREHOUSE_LINE.match(line):
            dropping = True
        elif not (dropping and line[:1] in (" ", "\t")):
            dropping = False
            kept.append(line)
    return (head + gap + "\n".join(kept)).rstrip()


def pr_body(commits: Sequence[Commit], closes: Iterable[str]) -> str:
    """The branch's own messages, oldest first, then the ``Closes`` lines."""
    parts = [strip_warehouse_trailers(c) for c in commits if not c.is_merge]
    footer = "\n".join(
        f"Closes #{number}"
        for number in dict.fromkeys(
            n for value in closes for n in re.findall(r"#([0-9]+)", value)
        )
    )
    body = "\n\n".join(part for part in parts if part)
    note = "\n\n(truncated: see the commit messages)"
    room = MAX_BODY_CHARS - (len(footer) + 2 if footer else 0)
    if len(body) > room:
        body = body[: room - len(note)] + note
    return "\n\n".join(part for part in (body, footer) if part)


# ---------------------------------------------------------------------------
# The queue (CI-S19 section 2, Q1 and Q3)
# ---------------------------------------------------------------------------


@dataclass(frozen=True)
class QueueState:
    depth: int  # queued runs, zombies excluded
    oldest_min: float  # age of the oldest live queued run; 0 if none


def measure_queue(api: GitHubApi, clock: Clock) -> QueueState:
    """Count the queue, leaving out zombies older than a day."""
    total, created = api.queued_runs()
    now = clock.now()
    ages = [(now - when).total_seconds() / 60 for when in created]
    live = [age for age in ages if age <= ZOMBIE_AFTER_MIN]
    zombies = len(ages) - len(live)
    return QueueState(max(0, total - zombies), max(live, default=0.0))


def room_problem(
    queue: QueueState,
    previous_oldest_min: float | None = None,
    elapsed_min: float | None = None,
) -> str | None:
    """Why a release is not allowed now, or ``None`` when it is.

    Q1: the depth must be at most :data:`MAX_QUEUED`.
    Q3: if the caller says what the oldest age was ``elapsed_min`` ago, and it
    has since grown by that whole interval, the queue's head is not moving:
    GitHub has stopped starting jobs. Treat the queue as full.
    """
    if queue.depth > MAX_QUEUED:
        return f"queue is full: {queue.depth} queued, limit {MAX_QUEUED}"
    if previous_oldest_min is not None and elapsed_min is not None:
        aged = queue.oldest_min - previous_oldest_min
        if aged >= elapsed_min - BACK_PRESSURE_TOLERANCE_MIN:
            return (
                f"back pressure: the oldest queued run aged {aged:.0f} of the "
                f"last {elapsed_min:.0f} minutes"
            )
    return None


# ---------------------------------------------------------------------------
# The warehouse (W3, O1, O3, O6)
# ---------------------------------------------------------------------------


@dataclass(frozen=True)
class Branch:
    """A warehoused branch and the verdict on it."""

    name: str
    commits: tuple[Commit, ...]  # its own commits, parents first
    metadata: Metadata
    blockers: tuple[str, ...]  # empty means releasable
    implicit_base: str | None = None  # a branch name

    @property
    def releasable(self) -> bool:
        return not self.blockers

    @property
    def warehoused(self) -> bool:
        """W2: a branch opts in with a ``Warehouse-Title``."""
        return self.metadata.title is not None

    @property
    def warehoused_at(self) -> int:
        """Author date of the oldest own commit: the FIFO key."""
        real = [c.author_time for c in self.commits if not c.is_merge]
        return min(real or (c.author_time for c in self.commits))

    @property
    def title(self) -> str:
        """The PR title, or for an unwarehoused branch its first subject."""
        if self.metadata.title:
            return self.metadata.title
        for commit in self.commits:
            if not commit.is_merge:
                return commit.message.strip().split("\n", 1)[0]
        return ""


@dataclass(frozen=True)
class _Reading:
    """What git alone says about a branch, before GitHub is asked anything."""

    commits: tuple[Commit, ...]  # its own commits
    metadata: Metadata
    implicit_base: str | None  # a branch name
    base_sha: str | None  # the commit it was found to be stacked on
    none_at: str | None  # the commit whose "Warehouse-Base: none" is in force


class _Survey:
    """One look at the warehouse: every answer is fetched at most once.

    Comparing each branch with every other would cost n * n processes if each
    comparison asked git again. Instead there is one ``git log`` per branch,
    kept here, and the comparisons are set intersections in memory.
    """

    def __init__(self, github: GitHubApi, git: Git, tips: dict[str, str]) -> None:
        self.github = github
        self.git = git
        self.tips = tips
        self.readings: dict[str, _Reading | None] = {}
        self._logs: dict[str, list[Commit]] = {}
        self._ids: dict[str, frozenset[str]] = {}
        self._pulls: dict[str, list[PullRequest]] = {}

    def log(self, name: str) -> list[Commit]:
        """main..branch."""
        if name not in self._logs:
            self._logs[name] = self.git.commits(name)
        return self._logs[name]

    def ids(self, name: str) -> frozenset[str]:
        if name not in self._ids:
            self._ids[name] = frozenset(c.sha for c in self.log(name))
        return self._ids[name]

    def pulls(self, name: str) -> list[PullRequest]:
        if name not in self._pulls:
            self._pulls[name] = self.github.pulls_for_head(name)
        return self._pulls[name]


class Warehouse:
    """The decisions about branches, given something to ask.

    A branch is warehoused when it is pushed, has a ``Warehouse-Title`` and
    has no PR. It is releasable when nothing blocks it::

        base (if any)          reached main?
        every Warehouse-After  merged into main?
        every commit           clearly this branch's own?
        every Warehouse- line  actually read by git?
    """

    def __init__(self, github: GitHubApi, git: Git) -> None:
        self.github = github
        self.git = git

    def name_problem(self, name: str) -> str | None:
        """Refuse names that could be read as an option or are not branches."""
        if name.startswith("-") or "@{" in name or not self.git.is_valid_branch(name):
            return f"not a valid branch name: {name!r}"
        if name == MAIN_BRANCH:
            return "main is not a warehoused branch"
        return None

    def _base_is_present(self, base: str | None) -> bool:
        # The sha check comes first: a trailer value must never reach git as
        # something it could mistake for an option.
        return base is not None and bool(_SHA.match(base)) and self.git.has_commit(base)

    def _implicit_base(self, name: str, survey: _Survey) -> tuple[str, str] | None:
        """The closest other branch this one is stacked on: (name, tip).

        A tip found in main..branch is by construction an ancestor of this
        branch that is not on main; a tip equal to our own is not a *proper*
        ancestor. No ``merge-base`` process per pair: just set lookups.
        """
        below = survey.ids(name) - {survey.tips.get(name)}
        found = [
            (len(survey.log(other)), other, tip)
            for other, tip in survey.tips.items()
            if tip in below and not self.name_problem(other)
        ]
        if not found:
            return None
        _, other, tip = max(found)
        return other, tip

    def _read(self, name: str, survey: _Survey) -> _Reading | None:
        """Work out a branch's base and own commits; ``None`` if it has none.

        A stacked branch also carries its base's commits, but its title, age
        and trailers must come from its own ones only.
        """
        if name in survey.readings:
            return survey.readings[name]
        commits = survey.log(name)
        stacked_on = self._implicit_base(name, survey)
        implicit = base_sha = None
        if stacked_on:
            above = self.git.commits(name, exclude=stacked_on[1])
            # A Warehouse-Base below that point is the base's own statement.
            if read_metadata_base(above) is None:
                (implicit, base_sha), commits = stacked_on, above
        if implicit is None:
            base = read_metadata(commits).base
            if self._base_is_present(base):
                base_sha, commits = base, self.git.commits(name, exclude=base)
        reading = None
        if commits:
            declared = read_metadata_base(commits)
            reading = _Reading(
                tuple(commits),
                read_metadata(commits),
                implicit,
                base_sha,
                declared[1] if declared and declared[0].lower() == "none" else None,
            )
        survey.readings[name] = reading
        return reading

    def _stacked_on(
        self, other: str, name: str, own: frozenset[str], survey: _Survey
    ) -> bool:
        """Is ``other`` built on top of ``name``, making ``name`` the lower one?"""
        tip = survey.tips[name]
        if tip != survey.tips[other] and tip in survey.ids(other):
            return True
        theirs = self._read(other, survey)
        return (
            theirs is not None
            and theirs.base_sha in own
            and own.isdisjoint(c.sha for c in theirs.commits)
        )

    def _shared_blockers(
        self, name: str, reading: _Reading, survey: _Survey
    ) -> list[str]:
        """Commits this branch cannot clearly call its own.

        Cost: n logs (already made for stack detection) and, for each branch
        judged, n set intersections: O(n * n * k) set lookups in all for n
        branches of k commits. GitHub is asked only about branches that do
        share something.
        """
        own = frozenset(c.sha for c in reading.commits)
        found = []
        for other in sorted(survey.tips):
            if other == name:
                continue
            shared = own & survey.ids(other)
            if not shared or self.name_problem(other):
                continue
            pulls = survey.pulls(other)
            merged = [p.number for p in pulls if p.reached_main]
            if merged:
                found.append(
                    f"carries {len(shared)} commits of {other}, merged as PR "
                    f"#{max(merged)}; replay onto origin/main (CI-S19 O4)"
                )
                continue
            if self._stacked_on(other, name, own, survey):
                continue
            # The newest shared commit, which is where the base would be.
            newest = [c.sha for c in reading.commits if c.sha in shared][-1]
            reason = f"shares {len(shared)} unmerged commits with {other}"
            open_prs = [p.number for p in pulls if p.state == "open"]
            if open_prs:
                found.append(
                    f"{reason}, open as PR #{max(open_prs)}; wait for it, or "
                    f"record Warehouse-Base: {newest}"
                )
            # "none" clears it only if the other branch did not write it.
            elif reading.none_at is None or reading.none_at in survey.ids(other):
                found.append(
                    f"{reason}; record Warehouse-Base: {newest} or Warehouse-Base: none"
                )
        return found

    def _judge(self, name: str, reading: _Reading, survey: _Survey) -> Branch:
        """Add the blockers, which need GitHub."""
        blockers = self._blockers(reading.metadata)
        base = reading.implicit_base
        if base and not any(p.reached_main for p in survey.pulls(base)):
            blockers = (
                (
                    f"implicit base {base} has not merged; release it first, or "
                    "record Warehouse-Base: none if it is not the base"
                ),
                *blockers,
            )
        blockers = (*blockers, *self._shared_blockers(name, reading, survey))
        return Branch(
            name, reading.commits, reading.metadata, blockers, reading.implicit_base
        )

    def _blockers(self, metadata: Metadata) -> tuple[str, ...]:
        """Everything that still has to happen before this branch may go."""
        found = [
            f"trailer ignored by git (not in the last paragraph): {line!r}"
            for line in metadata.misplaced
        ]
        if metadata.base is not None:
            problem = self._base_problem(metadata.base)
            if problem:
                found.append(problem)
        for entry in metadata.after:
            problem = self._after_problem(entry)
            if problem:
                found.append(problem)
        return tuple(found)

    def _base_problem(self, base: str) -> str | None:
        if not _SHA.match(base):
            return f"Warehouse-Base is not a full commit id: {base!r}"
        if self.git.has_commit(base) and self.git.is_ancestor(base, MAIN_REF):
            return None
        if any(pr.reached_main for pr in self.github.pulls_with_commit(base)):
            return None
        return (
            f"base {base[:12]} has not reached main; release it first, or replay "
            "onto origin/main and record Warehouse-Base: none"
        )

    def _after_problem(self, entry: str) -> str | None:
        number = _PR_REFERENCE.match(entry)
        if number:
            pull = self.github.pull(int(number[1]))
            if pull is not None and pull.reached_main:
                return None
            return f"waiting for PR {entry} to merge"
        if self.name_problem(entry):
            return f"Warehouse-After is neither #<PR> nor a branch: {entry!r}"
        if any(pr.reached_main for pr in self.github.pulls_for_head(entry)):
            return None
        return f"waiting for branch {entry} to merge"

    def listing(self, prefix: str, include_all: bool = False) -> list[Branch]:
        """W3: the warehoused branches under ``prefix``, oldest first.

        ``include_all`` adds the branches without a title that have no PR.
        """
        survey = _Survey(self.github, self.git, self.git.tips(prefix))
        found = []
        for name in sorted(survey.tips):
            if self.name_problem(name):
                continue
            reading = self._read(name, survey)
            # Untitled branches are dropped before GitHub is asked about them.
            if reading is None or not (include_all or reading.metadata.title):
                continue
            if not survey.pulls(name):
                found.append(self._judge(name, reading, survey))
        return sorted(found, key=lambda b: (b.warehoused_at, b.name))

    def next_branch(self, prefix: str) -> Branch | None:
        """O1: the longest-warehoused branch among the releasable ones.

        O2 (fixes jump the queue) is about pushes to PRs that are already
        open, not about warehoused branches, so it plays no part here.
        """
        return next((b for b in self.listing(prefix) if b.releasable), None)

    def releasable_branch(self, name: str, prefix: str) -> Branch:
        """Every check ``release`` makes about the branch itself."""
        problem = self.name_problem(name)
        if problem:
            raise Refusal(problem)
        pulls = self.github.pulls_for_head(name)
        if pulls:
            numbers = ", ".join(f"#{pr.number}" for pr in pulls)
            raise Refusal(f"{name} already has a PR: {numbers}")
        own_tip = self.git.tips(name)
        if name not in own_tip:
            raise Refusal(f"{name} is not on origin; push it first")
        # Our own tip must be known even if we are outside the prefix, or a
        # second name for the same commit would look like a base.
        survey = _Survey(self.github, self.git, self.git.tips(prefix) | own_tip)
        reading = self._read(name, survey)
        if reading is None:
            raise Refusal(f"{name} has no commits of its own")
        branch = self._judge(name, reading, survey)
        if not branch.warehoused:
            raise Refusal(f"{name} is not warehoused: it has no Warehouse-Title")
        if not branch.releasable:
            raise Refusal(f"{name} is not releasable: " + "; ".join(branch.blockers))
        if not self.git.is_ancestor(MAIN_REF, REMOTE_PREFIX + name):
            raise Refusal(
                f"{name} does not contain the current origin/main; merge or replay "
                "it, re-verify, push, then release"
            )
        return branch


# ---------------------------------------------------------------------------
# Concrete adapters: the only code that starts a process
# ---------------------------------------------------------------------------


@dataclass(frozen=True)
class Completed:
    returncode: int
    stdout: str
    stderr: str


#: Runs an argument list (never a shell) with optional standard input.
Runner = Callable[[Sequence[str], str | None], Completed]


def subprocess_runner(argv: Sequence[str], stdin: str | None = None) -> Completed:
    try:
        done = subprocess.run(
            list(argv),
            input=stdin,
            capture_output=True,
            encoding="utf-8",
            errors="replace",
            check=False,
            timeout=600,
        )
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        raise CommandError(f"cannot run {argv[0]}: {error}") from error
    return Completed(done.returncode, done.stdout, done.stderr)


def _failure(argv: Sequence[str], done: Completed) -> CommandError:
    detail = (done.stderr or done.stdout).strip() or "no message"
    return CommandError(f"{' '.join(argv[:4])} failed ({done.returncode}): {detail}")


class GitCli:
    """:class:`Git` on top of the ``git`` program."""

    #: NUL-separated, since a commit message cannot contain NUL.
    LOG_FORMAT = (
        "--format=%H%x00%at%x00%ct%x00%P%x00%B%x00%(trailers:only=true,unfold=true)%x00"
    )
    FIELDS = 6

    def __init__(self, run: Runner, directory: str = ".") -> None:
        self._run = run
        self._prefix = ["git", "-C", directory]

    def _git(self, *args: str, ok: Sequence[int] = (0,)) -> Completed:
        argv = [*self._prefix, *args]
        done = self._run(argv, None)
        if done.returncode not in ok:
            raise _failure([argv[0], *args], done)
        return done

    def fetch(self) -> None:
        self._git("fetch", "--quiet", "origin")

    def is_valid_branch(self, name: str) -> bool:
        argv = [*self._prefix, "check-ref-format", "--branch", name]
        done = self._run(argv, None)
        # --branch also expands shorthand such as @{-1}; demand an exact echo.
        return done.returncode == 0 and done.stdout.rstrip("\n") == name

    def tips(self, prefix: str) -> dict[str, str]:
        done = self._git(
            "for-each-ref",
            "--format=%(refname) %(objectname)",
            REMOTE_PREFIX + prefix,
        )
        # Ref names cannot contain spaces.
        pairs = (line.split(" ", 1) for line in done.stdout.splitlines())
        return {
            ref.removeprefix(REMOTE_PREFIX): tip
            for ref, tip in pairs
            if ref != REMOTE_PREFIX + "HEAD"
        }

    def commits(self, branch: str, exclude: str | None = None) -> list[Commit]:
        revisions = [REMOTE_PREFIX + branch, "^" + MAIN_REF]
        if exclude is not None:
            revisions.append("^" + exclude)
        done = self._git(
            "log",
            "--reverse",
            "--topo-order",
            "--no-show-signature",
            self.LOG_FORMAT,
            *revisions,
            "--",
        )
        parts = done.stdout.split("\0")
        found = []
        # Each record is FIELDS NUL-terminated values followed by a newline,
        # which therefore leads the next record's first field.
        for start in range(0, len(parts) - self.FIELDS + 1, self.FIELDS):
            record = parts[start : start + self.FIELDS]
            sha, authored, committed, parents, message, trailers = record
            found.append(
                Commit(
                    sha=sha.strip(),
                    author_time=int(authored),
                    commit_time=int(committed),
                    message=message,
                    trailers=trailers,
                    is_merge=len(parents.split()) > 1,
                )
            )
        return found

    def has_commit(self, sha: str) -> bool:
        argv = [*self._prefix, "cat-file", "-e", sha + "^{commit}"]
        return self._run(argv, None).returncode == 0

    def is_ancestor(self, ancestor: str, descendant: str) -> bool:
        done = self._git("merge-base", "--is-ancestor", ancestor, descendant, ok=(0, 1))
        return done.returncode == 0


def _timestamp(text: str) -> datetime:
    return datetime.fromisoformat(text.replace("Z", "+00:00"))


def _pull_from_json(data: dict) -> PullRequest:
    return PullRequest(
        number=int(data["number"]),
        state=data["state"],
        merged=bool(data.get("merged_at")),
        base=data["base"]["ref"],
        head_ref=data["head"]["ref"],
        head_sha=data["head"]["sha"],
    )


class GhCli:
    """:class:`GitHubApi` on top of ``gh api``."""

    def __init__(self, run: Runner, repo: str = REPO) -> None:
        self._run = run
        self._repo = repo
        self._owner = repo.split("/", 1)[0]

    def _api(
        self,
        path: str,
        *flags: str,
        stdin: str | None = None,
        missing: Sequence[str] = (),
    ) -> object:
        """Call ``gh api``; return parsed JSON.

        ``missing`` lists HTTP statuses that mean "there is no such thing"
        and give ``None`` instead of an error.
        """
        argv = ["gh", "api", *flags, f"repos/{self._repo}/{path}"]
        done = self._run(argv, stdin)
        if done.returncode != 0:
            if any(f"HTTP {code}" in done.stderr for code in missing):
                return None
            raise CommandError(
                f"gh api {path.split('?')[0]} failed ({done.returncode}): "
                f"{(done.stderr or done.stdout).strip() or 'no message'}"
            )
        if not done.stdout.strip():
            return None
        try:
            return json.loads(done.stdout)
        except ValueError as error:
            raise CommandError(f"gh api {path}: unreadable answer") from error

    def queued_runs(self) -> tuple[int, list[datetime]]:
        created: list[datetime] = []
        total = 0
        for page in range(1, MAX_RUN_PAGES + 1):
            data = self._api(f"actions/runs?status=queued&per_page=100&page={page}")
            total = max(total, data["total_count"])
            runs = data["workflow_runs"]
            created.extend(_timestamp(run["created_at"]) for run in runs)
            if len(runs) < 100:
                break
        return total, created

    def running_count(self) -> int:
        return self._api("actions/runs?status=in_progress&per_page=1")["total_count"]

    def unfinished_runs(self, head_sha: str) -> int:
        return sum(
            self._api(
                f"actions/runs?head_sha={quote(head_sha, safe='')}&status={status}&per_page=1"
            )["total_count"]
            for status in ("queued", "in_progress")
        )

    def pull(self, number: int) -> PullRequest | None:
        data = self._api(f"pulls/{int(number)}", missing=("404",))
        return None if data is None else _pull_from_json(data)

    def pulls_for_head(self, branch: str) -> list[PullRequest]:
        head = quote(f"{self._owner}:{branch}", safe="")
        data = self._api(f"pulls?head={head}&state=all&per_page=100")
        # GitHub ignores a head filter it cannot read and returns every PR,
        # so check each answer really is for this branch.
        pulls = [_pull_from_json(item) for item in data]
        return [pr for pr in pulls if pr.head_ref == branch]

    def pulls_with_commit(self, sha: str) -> list[PullRequest]:
        # 422 is GitHub's answer for a commit it has never seen.
        data = self._api(f"commits/{quote(sha, safe='')}/pulls", missing=("404", "422"))
        return [_pull_from_json(item) for item in data or []]

    def create_pull(self, *, head: str, title: str, body: str) -> int:
        # JSON on stdin: a long body would not fit in one argument.
        request = {
            "title": title,
            "head": head,
            "base": MAIN_BRANCH,
            "body": body,
            "draft": False,
        }
        data = self._api(
            "pulls", "-X", "POST", "--input", "-", stdin=json.dumps(request)
        )
        return int(data["number"])

    def enable_auto_merge(self, number: int) -> None:
        self._api(
            f"pulls/{int(number)}/ccr/auto_merge",
            "-X",
            "PUT",
            "-f",
            "merge_method=squash",
        )


class SystemClock:
    def now(self) -> datetime:
        return datetime.now(timezone.utc)


# ---------------------------------------------------------------------------
# Command line
# ---------------------------------------------------------------------------


def printable(text: str) -> str:
    """Untrusted text for a terminal: no escape sequences or line breaks."""
    return "".join(c if c.isprintable() else "?" for c in text)


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="ci_warehouse.py", description="Warehouse work until CI has room (CI-S19)."
    )
    parser.add_argument(
        "--repo", default=REPO, help="owner/name (default: %(default)s)"
    )
    parser.add_argument("-C", "--repo-dir", default=".", help="the git clone to read")
    commands = parser.add_subparsers(dest="command", required=True)

    status = commands.add_parser("status", help="queue depth and runs")
    status.add_argument(
        "--mine",
        type=int,
        action="append",
        default=[],
        metavar="PR",
        help="a PR this agent opened (repeatable); reports which are in flight",
    )
    can = commands.add_parser("can-release", help="exit 0 if one release is allowed")
    listing = commands.add_parser("list", help="warehoused branches (fetch first)")
    pick = commands.add_parser("next", help="the branch FIFO picks (fetch first)")
    release = commands.add_parser("release", help="open the PR for one branch")
    release.add_argument("branch")
    release.add_argument("--dry-run", action="store_true", help="print, change nothing")

    for command in (listing, pick, release):
        command.add_argument("--prefix", default=DEFAULT_PREFIX)
    listing.add_argument(
        "--all", action="store_true", help="also show branches without a title"
    )
    for command in (can, release):
        command.add_argument("--previous-oldest-min", type=float, metavar="N")
        command.add_argument("--elapsed-min", type=float, metavar="M")
    return parser


def _describe(branch: Branch, out: TextIO) -> None:
    when = datetime.fromtimestamp(branch.warehoused_at, timezone.utc)
    verdict = "releasable" if branch.releasable else "blocked"
    if not branch.warehoused:
        verdict = "not warehoused (no Warehouse-Title)"
    print(f"{printable(branch.name)}  {when:%Y-%m-%d %H:%M}Z  {verdict}", file=out)
    print(f"    title: {printable(branch.title)}", file=out)
    meta = branch.metadata
    for label, values in (
        ("implicit base", (branch.implicit_base,) if branch.implicit_base else ()),
        ("after", meta.after),
        ("base", (meta.base,) if meta.base and not branch.implicit_base else ()),
        ("closes", meta.closes),
        ("why blocked", branch.blockers),
    ):
        for value in values:
            # "implicit base <branch>" is the spec's wording; the rest are "key: value".
            colon = "" if label == "implicit base" else ":"
            print(f"    {label}{colon} {printable(value)}", file=out)


def _status(args: argparse.Namespace, api: GitHubApi, clock: Clock, out: TextIO) -> int:
    queue = measure_queue(api, clock)
    print(f"queued: {queue.depth} (zombies older than 24h excluded)", file=out)
    print(f"running: {api.running_count()}", file=out)
    print(f"oldest queued: {queue.oldest_min:.0f} min", file=out)
    if not args.mine:
        print("in flight: not asked (name your PRs with --mine)", file=out)
        return 0
    flying = []
    for number in args.mine:
        pull = api.pull(number)
        if pull and pull.state == "open" and api.unfinished_runs(pull.head_sha):
            flying.append(f"#{number}")
    print(f"in flight: {', '.join(flying) or 'none'}", file=out)
    return 0


def _release(
    args: argparse.Namespace,
    warehouse: Warehouse,
    clock: Clock,
    out: TextIO,
    err: TextIO,
) -> int:
    warehouse.git.fetch()  # "contains main" must mean main as it is now
    branch = warehouse.releasable_branch(args.branch, args.prefix)
    problem = room_problem(
        measure_queue(warehouse.github, clock),
        args.previous_oldest_min,
        args.elapsed_min,
    )
    if problem:
        raise Refusal(problem)
    title = branch.title
    body = pr_body(branch.commits, branch.metadata.closes)
    if args.dry_run:
        print(f"would open a PR: {printable(branch.name)} -> {MAIN_BRANCH}", file=out)
        print(f"title: {printable(title)}", file=out)
        print("body:", file=out)
        print("\n".join(printable(line) for line in body.split("\n")), file=out)
        print("would enable squash auto-merge", file=out)
        return 0
    number = warehouse.github.create_pull(head=branch.name, title=title, body=body)
    # Print first: if auto-merge fails the PR exists and its number matters.
    print(number, file=out)
    out.flush()
    try:
        warehouse.github.enable_auto_merge(number)
    except CommandError as error:
        raise CommandError(
            f"PR #{number} is open but auto-merge was NOT enabled: {error}"
        ) from error
    print(f"squash auto-merge enabled; now run /babysit-pr {number}", file=err)
    return 0


def main(
    argv: Sequence[str] | None = None,
    *,
    github: GitHubApi | None = None,
    git: Git | None = None,
    clock: Clock | None = None,
    run: Runner = subprocess_runner,
    out: TextIO | None = None,
    err: TextIO | None = None,
) -> int:
    """The application boundary: the one place real backends are chosen.

    Exit status: 0 done or allowed, 1 refused or nothing to do, 2 a failure.
    """
    out = out or sys.stdout
    err = err or sys.stderr
    parser = build_parser()
    args = parser.parse_args(argv)
    previous = getattr(args, "previous_oldest_min", None)
    elapsed = getattr(args, "elapsed_min", None)
    if (previous is None) != (elapsed is None):
        parser.error("--previous-oldest-min and --elapsed-min go together")
    if elapsed is not None and not (
        elapsed > BACK_PRESSURE_TOLERANCE_MIN and previous >= 0
    ):
        parser.error(
            f"--elapsed-min must exceed {BACK_PRESSURE_TOLERANCE_MIN:.0f} and "
            "--previous-oldest-min must not be negative"
        )
    github = github or GhCli(run, args.repo)
    git = git or GitCli(run, args.repo_dir)
    clock = clock or SystemClock()
    warehouse = Warehouse(github, git)

    try:
        if args.command == "status":
            return _status(args, github, clock, out)
        if args.command == "can-release":
            queue = measure_queue(github, clock)
            problem = room_problem(queue, previous, elapsed)
            print(
                f"no: {problem}" if problem else f"yes: {queue.depth} queued",
                file=out,
            )
            print(f"oldest queued: {queue.oldest_min:.0f} min", file=out)
            return 1 if problem else 0
        if args.command == "release":
            return _release(args, warehouse, clock, out, err)
        if args.command == "list":
            branches = warehouse.listing(args.prefix, args.all)
            for branch in branches:
                _describe(branch, out)
            count = sum(b.warehoused for b in branches)
            print(f"{count} warehoused branch(es)", file=out)
            return 0
        chosen = warehouse.next_branch(args.prefix)
        if chosen is None:
            print("nothing releasable", file=err)
            return 1
        print(printable(chosen.name), file=out)
        return 0
    except Refusal as refusal:
        print(f"refused: {printable(str(refusal))}", file=err)
        return 1
    except CommandError as error:
        print(f"error: {error}", file=err)
        return 2
    except (KeyError, TypeError, ValueError, AttributeError) as error:
        print(f"error: unexpected answer from gh or git: {error!r}", file=err)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
