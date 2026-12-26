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
    time: int  # committer date, seconds since the epoch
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

    def list_branches(self, prefix: str) -> list[str]: ...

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
    commits: tuple[Commit, ...]  # its own commits, oldest first
    metadata: Metadata
    blockers: tuple[str, ...]  # empty means releasable

    @property
    def releasable(self) -> bool:
        return not self.blockers

    @property
    def warehoused_at(self) -> int:
        """Committer date of the oldest own commit: the FIFO key."""
        real = [c.time for c in self.commits if not c.is_merge]
        return min(real or (c.time for c in self.commits))

    @property
    def title(self) -> str:
        if self.metadata.title:
            return self.metadata.title
        for commit in self.commits:
            if not commit.is_merge:
                return commit.message.strip().split("\n", 1)[0]
        return ""


class Warehouse:
    """The decisions about branches, given something to ask.

    A branch is warehoused when it is pushed and has no PR. It is releasable
    when nothing blocks it::

        base (if any)          reached main?
        every Warehouse-After  merged into main?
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

    def load(self, name: str) -> Branch | None:
        """Read one branch, or ``None`` if it has no commits of its own."""
        commits = self.git.commits(name)
        base = read_metadata(commits).base
        # A stacked branch also carries its base's commits; its title, age and
        # trailers must come from its own ones only.
        if self._base_is_present(base):
            commits = self.git.commits(name, exclude=base)
        if not commits:
            return None
        metadata = read_metadata(commits)
        return Branch(name, tuple(commits), metadata, self._blockers(metadata))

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
        return f"base {base[:12]} has not reached main"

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

    def listing(self, prefix: str) -> list[Branch]:
        """W3: every branch under ``prefix`` with no PR, oldest first."""
        found = []
        for name in self.git.list_branches(prefix):
            if self.name_problem(name) or self.github.pulls_for_head(name):
                continue
            branch = self.load(name)
            if branch is not None:
                found.append(branch)
        return sorted(found, key=lambda b: (b.warehoused_at, b.name))

    def next_branch(self, prefix: str) -> Branch | None:
        """O1: the longest-warehoused branch among the releasable ones.

        O2 (fixes jump the queue) is about pushes to PRs that are already
        open, not about warehoused branches, so it plays no part here.
        """
        return next((b for b in self.listing(prefix) if b.releasable), None)

    def releasable_branch(self, name: str) -> Branch:
        """Every check ``release`` makes about the branch itself."""
        problem = self.name_problem(name)
        if problem:
            raise Refusal(problem)
        pulls = self.github.pulls_for_head(name)
        if pulls:
            numbers = ", ".join(f"#{pr.number}" for pr in pulls)
            raise Refusal(f"{name} already has a PR: {numbers}")
        if name not in self.git.list_branches(name):
            raise Refusal(f"{name} is not on origin; push it first")
        branch = self.load(name)
        if branch is None:
            raise Refusal(f"{name} has no commits of its own")
        if not branch.releasable:
            raise Refusal(f"{name} is not releasable: " + "; ".join(branch.blockers))
        if not self.git.is_ancestor(MAIN_REF, REMOTE_PREFIX + name):
            raise Refusal(
                f"{name} does not contain the current origin/main; merge or replay "
                "it, re-verify, push, then release"
            )
        if not branch.title:
            raise Refusal(f"{name} has no title: add a Warehouse-Title trailer")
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
        "--format=%H%x00%ct%x00%P%x00%B%x00%(trailers:only=true,unfold=true)%x00"
    )
    FIELDS = 5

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

    def list_branches(self, prefix: str) -> list[str]:
        done = self._git("for-each-ref", "--format=%(refname)", REMOTE_PREFIX + prefix)
        return [
            line.removeprefix(REMOTE_PREFIX)
            for line in done.stdout.splitlines()
            if line != REMOTE_PREFIX + "HEAD"
        ]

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
            sha, time, parents, message, trailers = parts[start : start + self.FIELDS]
            found.append(
                Commit(
                    sha=sha.strip(),
                    time=int(time),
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

    for command in (listing, pick):
        command.add_argument("--prefix", default=DEFAULT_PREFIX)
    for command in (can, release):
        command.add_argument("--previous-oldest-min", type=float, metavar="N")
        command.add_argument("--elapsed-min", type=float, metavar="M")
    return parser


def _describe(branch: Branch, out: TextIO) -> None:
    when = datetime.fromtimestamp(branch.warehoused_at, timezone.utc)
    verdict = "releasable" if branch.releasable else "blocked"
    print(f"{printable(branch.name)}  {when:%Y-%m-%d %H:%M}Z  {verdict}", file=out)
    print(f"    title: {printable(branch.title)}", file=out)
    meta = branch.metadata
    for label, values in (
        ("after", meta.after),
        ("base", (meta.base,) if meta.base else ()),
        ("closes", meta.closes),
        ("why blocked", branch.blockers),
    ):
        for value in values:
            print(f"    {label}: {printable(value)}", file=out)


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
    branch = warehouse.releasable_branch(args.branch)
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
            branches = warehouse.listing(args.prefix)
            for branch in branches:
                _describe(branch, out)
            print(f"{len(branches)} warehoused branch(es)", file=out)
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
