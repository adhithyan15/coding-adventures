#!/usr/bin/env python3
"""CI queue gate: "may a pull request be released now?" (CI-S19, "The gate").

CI here runs on a free plan, so finished branches wait in the warehouse until
the queue has room. This script answers one question, read-only:

    ghosts_gt24h=2 queued=12 in_progress=8 oldest_queued_age_min=4
    open_prs=41 own_prs_queued=none GATE=open                  (one line)

The gate is open only when every row holds, and only when all of CI could be
read:

    condition                                               | otherwise
    --------------------------------------------------------+----------
    fewer than 50 live queued runs                          | closed
    at least one live run in progress                       | closed
    none of our open PRs (or the coordinator's) has queued  | closed
      checks                                                |
    fewer than 50 pull requests open                        | closed
    every answer was read and had the expected shape        | closed

A *ghost* is a run queued for more than 24 hours. It holds no runner and will
never start, so it is not counted.

Which text these numbers come from: they are the gate agreed on the release
queue, issue #23732 (2026-12-26). CI-S19 "The gate" as first merged names a
looser one (at most 75 queued, nothing else). This script applies the stricter
of the two, so a gate it calls open is open under both. No option loosens it.

"Our" pull requests are named by the caller: `--pr-author LOGIN` (every open
PR by that login) and `--prs 1,2` (those numbers, while open). At least one of
the two is required, because a condition that was not checked has not passed.
`--prs ""` states that there are none.

Exit status: 0 open, 1 closed, 2 could not tell (which is also closed).

Structure: the decision is a pure function of what two injected collaborators
report, an `api(path) -> parsed JSON` callable and a `clock() -> epoch seconds`
callable. Only the block at the bottom of this file touches the host (process,
clock, argv, stdout). It is a hand-written bridge: to be generated from Warrant
capability contracts once code/scripts has generated host interfaces. It needs
to run `gh api` (GET) and `git remote get-url origin`, and nothing else.
"""

from __future__ import annotations

import argparse
import json
import re
from collections.abc import Callable, Sequence
from dataclasses import asdict, dataclass
from datetime import datetime

Api = Callable[[str], object]
Clock = Callable[[], float]
Line = Callable[[str], None]

GHOST_AGE_SECONDS = 24 * 60 * 60
PAGE_SIZE = 100
MAX_PAGES = 10  # GitHub serves at most 1000 results of a filtered run listing.
QUEUE_LIMIT = 50  # open only when fewer live runs than this are queued
OPEN_PR_LIMIT = 50  # ... and fewer pull requests than this are open
MIN_IN_PROGRESS = 1  # ... and at least this many runs are running
# Run and check-run states that mean "not started yet".
WAITING = frozenset({"queued", "waiting", "pending", "requested"})

OPEN, CLOSED, UNKNOWN = 0, 1, 2

# Owner and repository names: letters, digits, "-", "_" and ".". The first
# character is not "-" or ".", which also rules out "." and ".." path segments.
_NAME = r"[A-Za-z0-9_][A-Za-z0-9_.-]*"
_REPOSITORY = re.compile(rf"{_NAME}/{_NAME}")
_SHA = re.compile(r"[0-9a-f]{40}")


class GateError(Exception):
    """CI could not be read, so the gate must stay closed."""


@dataclass(frozen=True)
class Run:
    """The one fact about a workflow run that the verdict needs."""

    age_seconds: float


@dataclass(frozen=True)
class PullRequest:
    number: int
    author: str
    head: str  # the 40-hex commit its checks run on


@dataclass(frozen=True)
class Verdict:
    ghosts_gt24h: int
    queued: int
    in_progress: int
    oldest_queued_age_min: int
    open_prs: int
    own_prs_queued: tuple[int, ...]
    gate: str

    def line(self) -> str:
        own = ",".join(map(str, self.own_prs_queued)) or "none"
        return (
            f"ghosts_gt24h={self.ghosts_gt24h} queued={self.queued} "
            f"in_progress={self.in_progress} "
            f"oldest_queued_age_min={self.oldest_queued_age_min} "
            f"open_prs={self.open_prs} own_prs_queued={own} GATE={self.gate}"
        )


def parse_repository(remote_url: str) -> str:
    """Turn a git remote URL into "owner/name".

    Handles `https://host/owner/name(.git)`, `git@host:owner/name.git` and proxy
    URLs that put the pair last in the path. The result goes into an API path,
    so anything outside the plain name alphabet is refused. The error message
    never repeats the URL, which may carry a credential.
    """
    url = remote_url.strip().rstrip("/").removesuffix(".git")
    match = re.search(rf"[/:]({_NAME}/{_NAME})\Z", url)
    if not match:
        raise GateError("cannot read owner/name from the origin remote; pass --repo")
    return match.group(1)


def _age(run: dict, now: float) -> float:
    """Seconds since the run (or its latest re-run) entered the queue."""
    stamp = run.get("run_started_at") or run["created_at"]
    try:
        moment = datetime.fromisoformat(stamp.replace("Z", "+00:00"))
    except ValueError as error:
        raise GateError("a run has an unreadable time") from error
    if moment.tzinfo is None:  # a local-time guess could make a ghost
        raise GateError("a run time has no zone")
    return now - moment.timestamp()


def _read_run(run: object, now: float) -> Run:
    """Check one run's shape."""
    if not isinstance(run, dict):
        raise GateError("a run is not an object")
    started = run.get("run_started_at")
    if not (
        isinstance(run.get("created_at"), str)
        and (started is None or isinstance(started, str))
    ):
        raise GateError("a run has a field of the wrong type")
    return Run(_age(run, now))


def _get(api: Api, path: str, what: str) -> object:
    """Call the injected API; any surprise at all means "closed"."""
    try:
        return api(path)
    except GateError:
        raise
    except Exception as error:
        raise GateError(f"bad {what}: {type(error).__name__}") from error


def _listing(body: object, key: str) -> tuple[list, int]:
    """Check a `{"total_count": n, key: [...]}` answer."""
    if not isinstance(body, dict):
        raise GateError("the listing is not an object")
    total, batch = body.get("total_count"), body.get(key)
    if type(total) is not int or total < 0:  # bool is an int, and is refused
        raise GateError("total_count is not a non-negative integer")
    if not isinstance(batch, list):
        raise GateError(f"{key} is not a list")
    return batch, total


def list_runs(
    api: Api, repository: str, status: str, now: float
) -> tuple[list[Run], int]:
    """Read every run with `status`, page by page.

    Returns the runs read and GitHub's total. All pages matter: the listing is
    newest first, so ghosts sit at the far end.
    """
    runs: list[Run] = []
    total = 0
    for page in range(1, MAX_PAGES + 1):
        path = (
            f"repos/{repository}/actions/runs"
            f"?status={status}&per_page={PAGE_SIZE}&page={page}"
        )
        body = _get(api, path, f"{status} listing")
        batch, page_total = _listing(body, "workflow_runs")
        runs += [_read_run(run, now) for run in batch]
        total = max(total, page_total)
        # Only a well-formed short page ends the listing.
        if len(batch) < PAGE_SIZE:
            break
    return runs, total


def _read_pull(pull: object) -> PullRequest:
    if not isinstance(pull, dict):
        raise GateError("a pull request is not an object")
    number, user, head = pull.get("number"), pull.get("user"), pull.get("head")
    login = user.get("login") if isinstance(user, dict) else None
    sha = head.get("sha") if isinstance(head, dict) else None
    if not (
        type(number) is int
        and isinstance(login, str)
        and isinstance(sha, str)
        and _SHA.fullmatch(sha)  # it goes into an API path
    ):
        raise GateError("a pull request has a field of the wrong type")
    return PullRequest(number, login, sha)


def list_open_pulls(api: Api, repository: str) -> list[PullRequest]:
    """Every open pull request. A listing that never ends closes the gate."""
    pulls: list[PullRequest] = []
    for page in range(1, MAX_PAGES + 1):
        path = f"repos/{repository}/pulls?state=open&per_page={PAGE_SIZE}&page={page}"
        batch = _get(api, path, "pull request listing")
        if not isinstance(batch, list):
            raise GateError("the pull request listing is not a list")
        pulls += [_read_pull(pull) for pull in batch]
        if len(batch) < PAGE_SIZE:
            return pulls
    raise GateError("too many open pull requests to read")


def has_queued_checks(api: Api, repository: str, sha: str) -> bool:
    """Whether any workflow run or check run on `sha` has not started yet.

    Both listings are needed: a queued workflow run may have no check runs yet,
    and a check run from another app belongs to no workflow run.
    """
    for endpoint, key in (
        (f"actions/runs?head_sha={sha}&", "workflow_runs"),
        (f"commits/{sha}/check-runs?", "check_runs"),
    ):
        for page in range(1, MAX_PAGES + 1):
            path = f"repos/{repository}/{endpoint}per_page={PAGE_SIZE}&page={page}"
            batch, _ = _listing(_get(api, path, f"{key} listing"), key)
            for item in batch:
                if not (isinstance(item, dict) and isinstance(item.get("status"), str)):
                    raise GateError(f"an entry of {key} has no status")
                if item["status"] in WAITING:
                    return True
            if len(batch) < PAGE_SIZE:
                break
        else:
            raise GateError(f"too many {key} to read")
    return False


def evaluate(
    api: Api,
    clock: Clock,
    repository: str,
    *,
    authors: Sequence[str] = (),
    numbers: Sequence[int] = (),
) -> Verdict:
    """Read CI and the open pull requests, and apply the table above."""
    now = clock()

    def split(status: str) -> tuple[list[Run], int, int]:
        runs, total = list_runs(api, repository, status, now)
        live = [r for r in runs if r.age_seconds <= GHOST_AGE_SECONDS]
        return live, total, len(runs) - len(live)

    waiting, total_queued, ghosts = split("queued")
    # Queued runs we could not page to are counted as live: err towards closed.
    queued = max(total_queued - ghosts, len(waiting))
    # Running runs count only when seen: an unread total cannot open the gate.
    running, _, _ = split("in_progress")

    pulls = list_open_pulls(api, repository)
    wanted = {author.casefold() for author in authors}
    own = tuple(
        sorted(
            {
                p.number
                for p in pulls
                if (p.number in numbers or p.author.casefold() in wanted)
                and has_queued_checks(api, repository, p.head)
            }
        )
    )

    is_open = (
        queued < QUEUE_LIMIT
        and len(running) >= MIN_IN_PROGRESS
        and not own
        and len(pulls) < OPEN_PR_LIMIT
    )
    oldest = max((r.age_seconds for r in waiting), default=0.0)
    return Verdict(
        ghosts_gt24h=ghosts,
        queued=queued,
        in_progress=len(running),
        oldest_queued_age_min=int(max(oldest, 0) // 60),
        open_prs=len(pulls),
        own_prs_queued=own,
        gate="open" if is_open else "closed",
    )


def _numbers(text: str) -> list[int]:
    """ "12,34" as [12, 34]; "" as []."""
    parts = [part.strip() for part in text.split(",") if part.strip()]
    if not all(re.fullmatch(r"[1-9][0-9]*", part) for part in parts):
        raise argparse.ArgumentTypeError("expected pull request numbers like 12,34")
    return [int(part) for part in parts]


def _arguments(argv: Sequence[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Read-only CI queue gate (CI-S19).")
    parser.add_argument("--repo", help="owner/name; default: the origin remote")
    parser.add_argument("--json", action="store_true", help="print JSON")
    parser.add_argument(
        "--pr-author",
        action="append",
        default=[],
        help="login whose open PRs must have no queued checks; repeatable",
    )
    parser.add_argument(
        "--prs",
        type=_numbers,
        help='your or the coordinator\'s PR numbers, e.g. 12,34; "" for none',
    )
    return parser.parse_args(argv)


def main(
    argv: Sequence[str],
    *,
    api: Api,
    clock: Clock,
    remote_url: Callable[[], str],
    out: Line,
) -> int:
    """Print the verdict and return the exit status. Never raises for CI trouble."""
    args = _arguments(argv)
    try:
        if args.prs is None and not any(args.pr_author):
            raise GateError("name your PRs with --pr-author or --prs")
        repository = args.repo or parse_repository(remote_url())
        if not _REPOSITORY.fullmatch(repository):
            raise GateError("--repo must be owner/name")
        verdict = evaluate(
            api,
            clock,
            repository,
            authors=args.pr_author,
            numbers=args.prs or (),
        )
    except GateError as error:
        failure = {"gate": "closed", "error": str(error)}
        out(json.dumps(failure) if args.json else f"GATE=closed error={error}")
        return UNKNOWN
    out(json.dumps(asdict(verdict)) if args.json else verdict.line())
    return OPEN if verdict.gate == "open" else CLOSED


# The host adapters. `run` is `subprocess.run`, handed in by the entry block, so
# these too can be tested with a fake.


def command_output(run: Callable, argv: list[str]) -> str:
    """Run a fixed argument list (no shell) and return its standard output."""
    try:
        done = run(argv, capture_output=True, text=True, check=True, timeout=60)
    except Exception as error:
        # Only the program name and the error type: stderr may quote a URL.
        raise GateError(f"{argv[0]} failed: {type(error).__name__}") from error
    return done.stdout


def gh_api(run: Callable) -> Api:
    """An `api` that GETs through the GitHub CLI."""

    def get(path: str) -> object:
        text = command_output(run, ["gh", "api", "--method", "GET", path])
        try:
            return json.loads(text)
        except ValueError as error:
            raise GateError("gh api returned something that is not JSON") from error

    return get


def origin_url(run: Callable) -> Callable[[], str]:
    return lambda: command_output(run, ["git", "remote", "get-url", "origin"])


if __name__ == "__main__":
    import subprocess
    import sys
    import time

    sys.exit(
        main(
            sys.argv[1:],
            api=gh_api(subprocess.run),
            clock=time.time,
            remote_url=origin_url(subprocess.run),
            out=print,
        )
    )
