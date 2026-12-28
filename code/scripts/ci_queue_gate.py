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
    every answer was read, whole and of the expected shape  | closed
    the local clock is within 5 minutes of the server's     | closed

A *ghost* is a run queued for more than 24 hours. It holds no runner and will
never start, so it is not counted.

Which text these numbers come from: they are the gate agreed on the release
queue, issue #23732 (2026-12-26). CI-S19 "The gate" as first merged names a
looser one (at most 75 queued, nothing else). This script applies the stricter
of the two, so a gate it calls open is open under both. No option loosens it.

"Our" pull requests are named by the caller: `--pr-author LOGIN` (every open
PR by that login) and `--prs 1,2` (those numbers, while open). At least one of
the two is required, because a condition that was not checked has not passed.
`--prs ""` states that there are none. An author who matches no open PR closes
the gate, because that is what a mistyped login looks like; say
`--allow-no-own-prs` when it is true that there are none.

"Whole": a listing that returns fewer distinct entries than the total GitHub
states is not believed. The pull request listing carries no total, so the total
comes from a search for the same pull requests.

"Now" is the server's `Date`, never the local clock: a fast local clock would
turn live queued runs into ghosts. The local clock is only a cross-check.

Exit status: 0 open, 1 closed, 2 could not tell (which is also closed).

Structure: the decision is a pure function of what two injected collaborators
report, an `api(path) -> Response` callable (parsed JSON and the server's date)
and a `clock() -> epoch seconds` callable. Only the block at the bottom of this file touches the host (process,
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
from email.utils import parsedate_to_datetime

Clock = Callable[[], float]
Line = Callable[[str], None]

MAX_SKEW_SECONDS = 5 * 60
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
_LOGIN = re.compile(r"[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})(\[bot\])?")


class GateError(Exception):
    """CI could not be read, so the gate must stay closed."""


@dataclass(frozen=True)
class Response:
    """One API answer: its parsed JSON and when the server says it sent it."""

    body: object
    date: float  # epoch seconds, from the Date header


Api = Callable[[str], Response]


@dataclass(frozen=True)
class Run:
    """The facts about a workflow run that the verdict needs."""

    id: int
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
    matched_prs: int
    unmatched_authors: tuple[str, ...]
    own_prs_queued: tuple[int, ...]
    gate: str

    def line(self) -> str:
        own = ",".join(map(str, self.own_prs_queued)) or "none"
        unmatched = ",".join(self.unmatched_authors)
        note = f"unmatched_authors={unmatched} " if unmatched else ""
        return (
            f"ghosts_gt24h={self.ghosts_gt24h} queued={self.queued} "
            f"in_progress={self.in_progress} "
            f"oldest_queued_age_min={self.oldest_queued_age_min} "
            f"open_prs={self.open_prs} matched_prs={self.matched_prs} "
            f"own_prs_queued={own} {note}GATE={self.gate}"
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


def _age(stamp: str, now: float) -> float:
    """Seconds from `stamp` to the server's now."""
    try:
        moment = datetime.fromisoformat(stamp.replace("Z", "+00:00"))
    except ValueError as error:
        raise GateError("a run has an unreadable time") from error
    if moment.tzinfo is None:  # a local-time guess could make a ghost
        raise GateError("a run time has no zone")
    age = now - moment.timestamp()
    if age < -MAX_SKEW_SECONDS:
        raise GateError("a run is timestamped in the server's future")
    return age


def _identity(item: object, what: str) -> int:
    """The integer id of a listed entry, used to count distinct entries."""
    if not isinstance(item, dict) or type(item.get("id")) is not int:
        raise GateError(f"an entry of {what} has no id")
    return item["id"]


def _read_run(run: object, now: float) -> Run:
    """Check one run's shape."""
    number = _identity(run, "workflow_runs")
    created, started = run.get("created_at"), run.get("run_started_at")
    if not (isinstance(created, str) and (started is None or isinstance(started, str))):
        raise GateError("a run has a field of the wrong type")
    age = _age(created, now)
    # A re-run entered the queue at its latest start.
    return Run(number, _age(started, now) if started else age)


def _get(api: Api, clock: Clock, path: str, what: str) -> Response:
    """Call the injected API; any surprise at all means "closed"."""
    try:
        response = api(path)
        if not isinstance(response, Response):
            raise GateError(f"bad {what}: not a response")
        skew = abs(clock() - response.date)
    except GateError:
        raise
    except Exception as error:
        raise GateError(f"bad {what}: {type(error).__name__}") from error
    if not skew <= MAX_SKEW_SECONDS:  # written so that NaN is refused too
        raise GateError("the local clock and the server differ by over 5 minutes")
    return response


def _whole(read: int, total: int, what: str) -> None:
    if read < total:
        raise GateError(f"the {what} listing is truncated: {read} of {total}")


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


def list_runs(api: Api, clock: Clock, repository: str, status: str) -> list[Run]:
    """Read every run with `status`, page by page, or raise.

    All pages matter: the listing is newest first, so ghosts sit at the far end.
    Each run is aged against the `Date` of the page that carried it.
    """
    runs: dict[int, Run] = {}
    total = 0
    for page in range(1, MAX_PAGES + 1):
        path = (
            f"repos/{repository}/actions/runs"
            f"?status={status}&per_page={PAGE_SIZE}&page={page}"
        )
        response = _get(api, clock, path, f"{status} listing")
        batch, page_total = _listing(response.body, "workflow_runs")
        for item in batch:
            run = _read_run(item, response.date)
            runs[run.id] = run
        total = max(total, page_total)
        # Only a well-formed short page ends the listing.
        if len(batch) < PAGE_SIZE:
            break
    _whole(len(runs), total, status)
    return list(runs.values())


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


def count_open_pulls(api: Api, clock: Clock, repository: str) -> int:
    """How many pull requests search says are open."""
    path = f"search/issues?q=repo:{repository}+is:pr+is:open&per_page=1"
    body = _get(api, clock, path, "pull request count").body
    if not (isinstance(body, dict) and body.get("incomplete_results") is False):
        raise GateError("the pull request count is incomplete")
    total = body.get("total_count")
    if type(total) is not int or total < 0:
        raise GateError("total_count is not a non-negative integer")
    return total


def list_open_pulls(api: Api, clock: Clock, repository: str) -> list[PullRequest]:
    """Every open pull request. A short or endless listing closes the gate."""
    total = count_open_pulls(api, clock, repository)
    pulls: dict[int, PullRequest] = {}
    for page in range(1, MAX_PAGES + 1):
        path = f"repos/{repository}/pulls?state=open&per_page={PAGE_SIZE}&page={page}"
        batch = _get(api, clock, path, "pull request listing").body
        if not isinstance(batch, list):
            raise GateError("the pull request listing is not a list")
        for item in batch:
            pull = _read_pull(item)
            pulls[pull.number] = pull
        if len(batch) < PAGE_SIZE:
            _whole(len(pulls), total, "pull request")
            return list(pulls.values())
    raise GateError("too many open pull requests to read")


def has_queued_checks(api: Api, clock: Clock, repository: str, sha: str) -> bool:
    """Whether any workflow run or check run on `sha` has not started yet.

    Both listings are needed: a queued workflow run may have no check runs yet,
    and a check run from another app belongs to no workflow run.
    """
    for endpoint, key in (
        (f"actions/runs?head_sha={sha}&", "workflow_runs"),
        (f"commits/{sha}/check-runs?", "check_runs"),
    ):
        seen: set[int] = set()
        total = 0
        for page in range(1, MAX_PAGES + 1):
            path = f"repos/{repository}/{endpoint}per_page={PAGE_SIZE}&page={page}"
            body = _get(api, clock, path, f"{key} listing").body
            batch, page_total = _listing(body, key)
            for item in batch:
                seen.add(_identity(item, key))
                if not isinstance(item.get("status"), str):
                    raise GateError(f"an entry of {key} has no status")
                if item["status"] in WAITING:
                    return True  # closed whatever the rest of the listing says
            total = max(total, page_total)
            if len(batch) < PAGE_SIZE:
                break
        else:
            raise GateError(f"too many {key} to read")
        _whole(len(seen), total, key)
    return False


def evaluate(
    api: Api,
    clock: Clock,
    repository: str,
    *,
    authors: Sequence[str] = (),
    numbers: Sequence[int] = (),
    allow_no_own_prs: bool = False,
) -> Verdict:
    """Read CI and the open pull requests, and apply the table above."""

    def split(status: str) -> tuple[list[Run], int]:
        runs = list_runs(api, clock, repository, status)
        live = [r for r in runs if r.age_seconds <= GHOST_AGE_SECONDS]
        return live, len(runs) - len(live)

    waiting, ghosts = split("queued")
    running, _ = split("in_progress")

    pulls = list_open_pulls(api, clock, repository)
    wanted = {author.casefold() for author in authors}
    ours = [p for p in pulls if p.number in numbers or p.author.casefold() in wanted]
    present = {p.author.casefold() for p in pulls}
    unmatched = (
        ()
        if allow_no_own_prs
        else tuple(sorted(a for a in set(authors) if a.casefold() not in present))
    )
    own = tuple(
        sorted(
            p.number for p in ours if has_queued_checks(api, clock, repository, p.head)
        )
    )

    is_open = (
        len(waiting) < QUEUE_LIMIT
        and len(running) >= MIN_IN_PROGRESS
        and not own
        and not unmatched
        and len(pulls) < OPEN_PR_LIMIT
    )
    oldest = max((r.age_seconds for r in waiting), default=0.0)
    return Verdict(
        ghosts_gt24h=ghosts,
        queued=len(waiting),
        in_progress=len(running),
        oldest_queued_age_min=int(max(oldest, 0) // 60),
        open_prs=len(pulls),
        matched_prs=len(ours),
        unmatched_authors=unmatched,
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
    parser.add_argument(
        "--allow-no-own-prs",
        action="store_true",
        help="do not close the gate when a --pr-author has no open PR",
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
        if args.prs is None and not args.pr_author:
            raise GateError("name your PRs with --pr-author or --prs")
        if not all(_LOGIN.fullmatch(author) for author in args.pr_author):
            raise GateError("--pr-author is not a GitHub login")
        repository = args.repo or parse_repository(remote_url())
        if not _REPOSITORY.fullmatch(repository):
            raise GateError("--repo must be owner/name")
        verdict = evaluate(
            api,
            clock,
            repository,
            authors=args.pr_author,
            numbers=args.prs or (),
            allow_no_own_prs=args.allow_no_own_prs,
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


def parse_response(text: str) -> Response:
    """Split `gh api -i` output into its JSON body and its `Date`."""
    head, blank, body = text.replace("\r\n", "\n").partition("\n\n")
    lines = head.split("\n")
    if not (blank and re.match(r"HTTP/[0-9.]+ 200\b", lines[0])):
        raise GateError("gh api did not return a 200 response with headers")
    dates = [
        value.strip()
        for name, _, value in (line.partition(":") for line in lines[1:])
        if name.strip().casefold() == "date"
    ]
    if len(dates) != 1:
        raise GateError("the response has no single Date header")
    try:
        sent = parsedate_to_datetime(dates[0])
        if sent.tzinfo is None:
            raise ValueError("no zone")
        return Response(json.loads(body), sent.timestamp())
    except (TypeError, ValueError) as error:
        raise GateError("gh api returned an unreadable date or body") from error


def gh_api(run: Callable) -> Api:
    """An `api` that GETs through the GitHub CLI, keeping the headers."""

    def get(path: str) -> Response:
        argv = ["gh", "api", "-i", "--method", "GET", path]
        return parse_response(command_output(run, argv))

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
