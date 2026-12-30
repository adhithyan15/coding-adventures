"""Plan cooperative warehouse releases from issue #23732 and live GitHub data."""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
from collections import Counter, defaultdict
from collections.abc import Callable, Sequence
from dataclasses import dataclass
from datetime import UTC, datetime, timedelta
from pathlib import Path
from urllib.parse import urlencode, urlsplit

REPOSITORY = "adhithyan15/coding-adventures"
ISSUE = 23732
SHA = re.compile(r"[0-9a-f]{40}")
REVIEW = re.compile(
    r"SECURITY REVIEW PASSED at (?:([0-9a-f]{40})|this head \(([0-9a-f]{40})\))"
    r"(?:[.,; (—–-][^\r\n]*)?",
    re.IGNORECASE,
)
REF = re.compile(r"[A-Za-z0-9][A-Za-z0-9./_-]*")
RELEASE = re.compile(
    r"(?im)^(?:- )?Released:\s+`?([A-Za-z0-9./_-]+)`?\s+is now "
    r"(?P<target>#(?P<plain_number>\d+)|"
    r"\[#(?P<label_number>\d+)\]"
    r"\(https://github\.com/adhithyan15/coding-adventures/pull/(?P<link_number>\d+)\))"
)
UPDATE_SLOT = re.compile(
    r"(?im)^(?:- )?(?:Update-push slot granted|Used the .*? update-push slot)[^\n]*?#(\d+)"
)
MERGE_TRIGGER = re.compile(r"(?m)^Merge-trigger: #([1-9][0-9]*)@([0-9a-f]{40})$")
ACTIVATION_MERGE = (23720, "2d8ed52c1f3924ec4028b43f1f5b3f7d831a8e68")
TICK_MINUTES = 20
WAITING = {"QUEUED", "PENDING", "REQUESTED", "WAITING", "EXPECTED"}
RUNNER_FAMILIES = {"ubuntu", "windows", "macos"}


class QueueError(Exception):
    """An incomplete read prevents the coordinator from using the plan."""


@dataclass(frozen=True)
class Request:
    branch: str
    head: str
    requester: str
    after: tuple[str, ...]
    review: str
    first: str
    comment: int
    title: str

    def reviewed(self) -> bool:
        verdict = REVIEW.fullmatch(self.review.strip())
        return verdict is not None and (verdict[1] or verdict[2]).lower() == self.head


@dataclass
class Queue:
    requests: dict[str, Request]
    previous_heads: dict[str, set[str]]
    releases: dict[str, int]
    update_slots: set[int]
    slot_used: bool
    slot_receipts: list[tuple[datetime, tuple[int, str] | None]]
    merge_triggers: set[tuple[int, str]]
    merge_triggers_by_pr: dict[int, str]
    merge_trigger_actions: dict[tuple[int, str], tuple[str, int, str, str | None]]


@dataclass(frozen=True)
class MergeEvent:
    number: int
    sha: str
    merged_at: datetime


@dataclass(frozen=True)
class RunnerFootprint:
    """Reviewed runner-family projection for one exact head against one main."""

    branch: str
    head: str
    main: str
    families: frozenset[str]


def parse_runner_footprint(value: str) -> RunnerFootprint:
    """Parse BRANCH@HEAD@MAIN=ubuntu,windows without accepting unknown labels."""
    target, separator, family_text = value.partition("=")
    branch, marker, main = target.rpartition("@")
    branch, head_marker, head = branch.rpartition("@")
    families = frozenset(part.strip().lower() for part in family_text.split(","))
    if (
        not separator or not marker or not head_marker or not valid_branch(branch)
        or not SHA.fullmatch(head) or not SHA.fullmatch(main)
        or not families or "" in families or not families <= RUNNER_FAMILIES
    ):
        raise argparse.ArgumentTypeError(
            "--runner-footprint requires BRANCH@FULL_HEAD@FULL_MAIN=ubuntu,windows,macos"
        )
    return RunnerFootprint(branch, head, main, families)


def valid_branch(branch: str) -> bool:
    return bool(REF.fullmatch(branch)) and ".." not in branch and all(
        part and not part.startswith(".") and not part.endswith((".", ".lock"))
        for part in branch.split("/")
    )


def runner_family(label: object) -> str | None:
    """Collapse supported hosted-image versions into a conservative family."""
    if not isinstance(label, str):
        return None
    normalized = label.strip().lower()
    if re.fullmatch(r"ubuntu-(?:latest|\d{2}\.04(?:-arm)?)", normalized):
        return "ubuntu"
    if re.fullmatch(r"windows-(?:latest|20\d\d)", normalized):
        return "windows"
    if re.fullmatch(r"macos-(?:latest|\d{2})", normalized):
        return "macos"
    return None


def pull_association_matches(rows: object, pull: dict, head: str) -> bool:
    """Require one well-shaped exact PR/head/main association from Actions."""
    if not isinstance(rows, list):
        return False
    for row in rows:
        if not isinstance(row, dict):
            return False
        pr_head, base = row.get("head"), row.get("base")
        if not isinstance(pr_head, dict) or not isinstance(base, dict):
            return False
        if row.get("number") == pull.get("number"):
            return pr_head.get("sha") == head and base.get("ref") == "main"
    return False


def parse_hold(value: str) -> tuple[str, str, str]:
    """Parse an exact reviewed head and one-line reason for a known CI hold."""
    target, separator, reason = value.partition("=")
    branch, marker, head = target.rpartition("@")
    reason = reason.strip()
    if (
        not separator
        or not marker
        or not valid_branch(branch)
        or not SHA.fullmatch(head)
        or not reason
        or "\n" in reason
        or "\r" in reason
    ):
        raise argparse.ArgumentTypeError("--hold requires BRANCH@FULL_SHA=REASON")
    return branch, head, reason


def parse_merge_event(value: str) -> tuple[int, str]:
    """Parse one exact pull request and merge commit as an admission event."""
    number, separator, sha = value.partition("@")
    if not separator or not number.isdecimal() or int(number) < 1 or not SHA.fullmatch(sha):
        raise argparse.ArgumentTypeError("--after-merge requires PR@FULL_MERGE_SHA")
    return int(number), sha


def release_tick(moment: datetime) -> datetime:
    """Return the start of the UTC 20-minute tick containing a timestamp."""
    if moment.tzinfo is None:
        raise QueueError("release timestamps must include a timezone")
    utc = moment.astimezone(UTC)
    return utc.replace(minute=(utc.minute // TICK_MINUTES) * TICK_MINUTES, second=0, microsecond=0)


def read_queue(comments: list[dict], now: datetime, *, tick_based: bool = True) -> Queue:
    """Interpret owner comments in creation order. A change of head keeps a turn."""
    queue = Queue({}, defaultdict(set), {}, set(), False, [], set(), {}, {})
    current_tick = release_tick(now) if tick_based else None
    for row in sorted(comments, key=lambda row: (row["created_at"], row["id"])):
        if row["author_association"] != "OWNER":
            continue
        body = row["body"].replace("\r\n", "\n")
        kind, _, rest = body.partition("\n")
        if kind.startswith("coordinator-note"):
            releases = []
            for match in RELEASE.finditer(body):
                label_number = match["label_number"]
                link_number = match["link_number"]
                if label_number is not None and label_number != link_number:
                    continue
                number = match["plain_number"] or link_number
                releases.append((match[1], int(number)))
            slot_numbers = [int(number) for number in UPDATE_SLOT.findall(body)]
            slots = set(slot_numbers)
            triggers = []
            for line in body.splitlines():
                if line.startswith("Merge-trigger:"):
                    if kind != "coordinator-note v1":
                        raise QueueError("Merge-trigger requires coordinator-note v1")
                    match = MERGE_TRIGGER.fullmatch(line)
                    if match is None:
                        raise QueueError("invalid Merge-trigger receipt")
                    triggers.append((int(match[1]), match[2]))
            if triggers and len(triggers) != 1:
                raise QueueError("a release receipt must contain one Merge-trigger")
            if triggers:
                number, sha = triggers[0]
                previous_sha = queue.merge_triggers_by_pr.get(number)
                if previous_sha is not None and previous_sha != sha:
                    raise QueueError("conflicting Merge-trigger SHAs for one PR")
                queue.merge_triggers_by_pr[number] = sha
                reviewed_heads = re.findall(r"(?i)\breviewed head ([0-9a-f]{40})\b", body)
                if len(reviewed_heads) != 1:
                    raise QueueError("Merge-trigger receipt must name one reviewed head")
                if len(releases) + len(slot_numbers) != 1:
                    raise QueueError("Merge-trigger receipt must contain one release or update action")
                reviewed_head = reviewed_heads[0].lower()
                if releases:
                    action = ("release", releases[0][1], reviewed_head, releases[0][0])
                else:
                    action = ("update", slot_numbers[0], reviewed_head, None)
                previous_action = queue.merge_trigger_actions.get((number, sha))
                if previous_action is not None and previous_action != action:
                    raise QueueError("one merge credit cannot fund different receipt actions")
                queue.merge_trigger_actions[(number, sha)] = action
                if any(event_number == number and event_sha != sha for event_number, event_sha in queue.merge_triggers):
                    raise QueueError("conflicting Merge-trigger SHAs for one PR")
            queue.releases.update(releases)
            queue.update_slots.update(slots)
            created_at = datetime.fromisoformat(row["created_at"])
            if releases or slots:
                if created_at.tzinfo is None:
                    raise QueueError("release timestamps must include a timezone")
                updated_at = datetime.fromisoformat(row.get("updated_at") or row["created_at"])
                if updated_at.tzinfo is None:
                    raise QueueError("release timestamps must include a timezone")
                trigger = triggers[0] if triggers else None
                queue.slot_receipts.append((max(created_at, updated_at).astimezone(UTC), trigger))
                if trigger is not None:
                    queue.merge_triggers.add(trigger)
                if tick_based:
                    queue.slot_used |= release_tick(created_at) == current_tick
            elif triggers:
                raise QueueError("Merge-trigger receipt does not name a release or update slot")
            continue
        if kind not in {"queue-request v1", "queue-withdraw v1"}:
            continue
        header = re.split(r"(?m)^body:", rest, maxsplit=1)[0]
        fields = dict(
            re.findall(r"(?m)^(branch|head|requester|after|review|title):[ \t]*(.*)$", header)
        )
        branch, requester = fields.get("branch", "").strip(), fields.get("requester", "").strip()
        if not requester or not valid_branch(branch):
            continue
        previous = queue.requests.get(branch)
        if kind == "queue-withdraw v1":
            if previous is not None and previous.requester == requester:
                queue.requests.pop(branch)
            continue
        first = previous.first if previous and previous.requester == requester else row["created_at"]
        after = fields.get("after", "").strip()
        dependencies = () if after == "none" else tuple(part.strip() for part in after.split(","))
        head = fields.get("head", "").strip()
        queue.requests[branch] = Request(
            branch, head, requester, dependencies, fields.get("review", ""), first,
            row["id"], fields.get("title", ""),
        )
        if SHA.fullmatch(head):
            queue.previous_heads[branch].add(head)
    return queue


def check_waiting(pull: dict) -> bool:
    checks = pull["statusCheckRollup"]
    return not checks or any((row.get("status") or row.get("state")) in WAITING for row in checks)


def gate_reasons(
    queued: int, running: int, open_count: int, waiting_prs: list[int], slot_used: bool
) -> list[str]:
    reasons = []
    if queued >= 50:
        reasons.append("50 or more live queued runs")
    if running < 1:
        reasons.append("no Actions run in progress")
    if open_count >= 50:
        reasons.append("50 or more open PRs")
    if waiting_prs:
        reasons.append("queued or unreported checks on " + ", ".join(f"#{n}" for n in waiting_prs))
    if slot_used:
        reasons.append("this UTC 20-minute tick already has a release or update slot")
    return reasons


class Reader:
    """Read GitHub and Git through one injected command boundary."""

    def __init__(self, run: Callable[[list[str]], str]) -> None:
        self.run = run

    def api(self, path: str, **query: str | int) -> dict | list:
        suffix = "?" + urlencode(query) if query else ""
        return json.loads(self.run(["gh", "api", f"repos/{REPOSITORY}/{path}{suffix}"]))

    def complete_api_rows(self, path: str, key: str, **query: str | int) -> list[dict] | None:
        """Read one complete REST collection without accepting changing pages."""
        rows = []
        total = None
        for page in range(1, 101):
            data = self.api(path, **query, per_page=100, page=page)
            if not isinstance(data, dict) or not isinstance(data.get(key), list):
                return None
            batch = data[key]
            if any(not isinstance(row, dict) for row in batch):
                return None
            if type(data.get("total_count")) is not int:
                return None
            if total is None:
                total = data["total_count"]
            elif total != data["total_count"]:
                return None
            rows.extend(batch)
            if len(rows) >= total:
                return rows if len(rows) == total else None
            if len(batch) < 100:
                return None
        return None

    def comments(self) -> list[dict]:
        comments = []
        for page in range(1, 101):
            batch = self.api(f"issues/{ISSUE}/comments", per_page=100, page=page)
            if not isinstance(batch, list):
                raise QueueError("the issue comments response is incomplete")
            comments.extend(batch)
            if len(batch) < 100:
                return comments
        raise QueueError("could not read every page of the issue")

    def open_pulls(self) -> list[dict]:
        return json.loads(self.run([
            "gh", "pr", "list", "--repo", REPOSITORY, "--state", "open", "--limit", "100",
            "--json", "number,headRefName,headRefOid,baseRefName,isCrossRepository,isDraft,autoMergeRequest,statusCheckRollup",
        ]))

    def history(self, branch: str) -> list[dict]:
        owner = REPOSITORY.split("/")[0]
        rows = self.api("pulls", head=f"{owner}:{branch}", state="all", per_page=100)
        if not isinstance(rows, list) or len(rows) == 100:
            raise QueueError(f"could not confirm complete PR history for {branch}")
        return rows

    def run_count(self, status: str, now: datetime) -> int:
        query = {"status": status, "per_page": 1}
        if status == "queued":
            query["created"] = ">=" + (now - timedelta(hours=24)).strftime("%Y-%m-%dT%H:%M:%SZ")
        data = self.api("actions/runs", **query)
        count = data["total_count"]
        if type(count) is not int or count < 0:
            raise QueueError("GitHub did not return a valid Actions count")
        return count

    def queued_runner_families(self, pull: dict) -> frozenset[str] | None:
        """Map this exact PR head's pending check contexts to real queued job labels.

        A missing or ambiguous link means the runner is unknown. We do not infer
        labels from workflow, check, or job names.
        """
        head = pull.get("headRefOid")
        rows = pull.get("statusCheckRollup")
        if (
            not isinstance(head, str) or not SHA.fullmatch(head) or not isinstance(rows, list) or not rows
            or pull.get("baseRefName") != "main"
        ):
            return None
        pending = [row for row in rows if (row.get("status") or row.get("state")) in WAITING]
        if not pending:
            return frozenset()

        checks = self.complete_api_rows(f"commits/{head}/check-runs", "check_runs")
        if checks is None:
            return None
        check_ids = [check.get("id") for check in checks]
        if (
            any(type(check_id) is not int or check_id < 1 for check_id in check_ids)
            or len(set(check_ids)) != len(check_ids)
        ):
            return None

        selected = []
        for row in pending:
            details = row.get("detailsUrl") or row.get("details_url")
            matches = [check for check in checks if check.get("details_url") == details]
            if not isinstance(details, str) or len(matches) != 1 or matches[0].get("head_sha") != head:
                return None
            check = matches[0]
            if type(check.get("id")) is not int or check["id"] < 1:
                return None
            check_url = check.get("url")
            if not isinstance(check_url, str):
                return None
            check_url_parts = urlsplit(check_url or "")
            check_suite = check.get("check_suite")
            if (
                check.get("status") != "queued"
                or check_url_parts.scheme != "https"
                or check_url_parts.netloc != "api.github.com"
                or check_url_parts.query or check_url_parts.fragment
                or not re.fullmatch(
                    rf"/repos/{re.escape(REPOSITORY)}/check-runs/[1-9][0-9]*",
                    check_url_parts.path,
                )
                or not isinstance(check.get("app"), dict)
                or check["app"].get("slug") != "github-actions"
                or not isinstance(check_suite, dict)
                or type(check_suite.get("id")) is not int
                or check_url_parts.path.rsplit("/", 1)[-1] != str(check["id"])
            ):
                return None
            details_parts = urlsplit(details)
            details_match = re.fullmatch(
                rf"/{re.escape(REPOSITORY)}/actions/runs/([1-9][0-9]*)/job/([1-9][0-9]*)",
                details_parts.path,
            )
            if (
                details_parts.scheme != "https" or details_parts.netloc != "github.com"
                or details_parts.query or details_parts.fragment or details_match is None
            ):
                return None
            selected.append((check, int(details_match[1]), int(details_match[2])))

        selected_check_ids = {check["id"] for check, _, _ in selected}
        if len(selected_check_ids) != len(selected) or {
            check["id"] for check in checks if check.get("status") == "queued"
        } != selected_check_ids:
            return None

        workflow_runs = self.complete_api_rows("actions/runs", "workflow_runs", head_sha=head)
        if workflow_runs is None:
            return None
        workflow_ids = [row.get("id") for row in workflow_runs]
        if (
            any(type(run_id) is not int or run_id < 1 for run_id in workflow_ids)
            or len(set(workflow_ids)) != len(workflow_ids)
        ):
            return None
        workflow_by_id = {row["id"]: row for row in workflow_runs}
        if not {run_id for _, run_id, _ in selected} <= set(workflow_by_id):
            return None
        selected_run_ids = {run_id for _, run_id, _ in selected}
        for run in workflow_runs:
            if run.get("head_sha") != head:
                return None
            if run.get("event") not in {"pull_request", "push"} or run.get("status") not in {
                "queued", "waiting", "requested", "pending",
            } or run["id"] in selected_run_ids:
                continue
            if run["event"] == "push":
                relevant = run.get("head_branch") == pull.get("headRefName")
            else:
                associations = run.get("pull_requests")
                if not isinstance(associations, list):
                    return None
                relevant = any(
                    association.get("number") == pull.get("number")
                    and association.get("head", {}).get("sha") == head
                    and association.get("base", {}).get("ref") == "main"
                    for association in associations
                )
            if relevant or run["event"] == "pull_request":
                return None

        families = set()
        jobs_by_run: dict[int, list[dict]] = {}
        run_attempts: dict[int, int] = {}
        run_suite_ids: dict[int, int] = {}
        for check, run_id, job_id in selected:
            if run_id not in jobs_by_run:
                workflow_run = self.api(f"actions/runs/{run_id}")
                if (
                    not isinstance(workflow_run, dict)
                    or workflow_run.get("id") != run_id
                    or workflow_run.get("head_sha") != head
                    or workflow_run.get("event") != "pull_request"
                    or workflow_run.get("status") not in {"queued", "in_progress"}
                    or workflow_run.get("check_suite_id") != check["check_suite"]["id"]
                    or type(workflow_run.get("run_attempt")) is not int
                ):
                    return None
                if not pull_association_matches(workflow_run.get("pull_requests"), pull, head):
                    return None
                run_attempts[run_id] = workflow_run["run_attempt"]
                run_suite_ids[run_id] = workflow_run["check_suite_id"]
                jobs = []
                job_total = None
                for page in range(1, 101):
                    data = self.api(f"actions/runs/{run_id}/jobs", per_page=100, page=page)
                    if not isinstance(data, dict) or not isinstance(data.get("jobs"), list):
                        return None
                    batch = data["jobs"]
                    if type(data.get("total_count")) is not int:
                        return None
                    if job_total is None:
                        job_total = data["total_count"]
                    elif job_total != data["total_count"]:
                        return None
                    jobs.extend(batch)
                    if len(jobs) >= job_total:
                        if len(jobs) != job_total:
                            return None
                        break
                    if len(batch) < 100:
                        return None
                else:
                    return None
                job_ids = [job.get("id") for job in jobs]
                if (
                    any(type(job_id) is not int or job_id < 1 for job_id in job_ids)
                    or len(set(job_ids)) != len(job_ids)
                ):
                    return None
                for job in jobs:
                    if (
                        job.get("run_id") != run_id
                        or job.get("run_attempt") != run_attempts[run_id]
                        or job.get("head_sha") != head
                    ):
                        return None
                    status = job.get("status")
                    if status not in {"queued", "in_progress", "completed"}:
                        return None
                    if status == "queued":
                        labels = job.get("labels")
                        job_check_url = job.get("check_run_url")
                        job_check_parts = urlsplit(job_check_url if isinstance(job_check_url, str) else "")
                        if not isinstance(labels, list) or not labels:
                            return None
                        if (
                            not isinstance(job_check_url, str)
                            or job_check_parts.scheme != "https"
                            or job_check_parts.netloc != "api.github.com"
                            or job_check_parts.query or job_check_parts.fragment
                            or not re.fullmatch(
                                rf"/repos/{re.escape(REPOSITORY)}/check-runs/[1-9][0-9]*",
                                job_check_parts.path,
                            )
                        ):
                            return None
                        for label in labels:
                            family = runner_family(label)
                            if family is None:
                                return None
                            families.add(family)
                jobs_by_run[run_id] = jobs
            if check["check_suite"]["id"] != run_suite_ids[run_id]:
                return None
            matches = [job for job in jobs_by_run[run_id] if (
                job.get("id") == job_id
                and job.get("run_id") == run_id
                and job.get("run_attempt") == run_attempts[run_id]
                and job.get("head_sha") == head
                and isinstance(job.get("check_run_url"), str)
                and job.get("check_run_url") == check.get("url")
            )]
            if len(matches) != 1:
                return None
            job = matches[0]
            if job.get("status") != "queued" or not isinstance(job.get("labels"), list) or not job["labels"]:
                return None
        for run in workflow_runs:
            if (
                run.get("event") not in {"pull_request", "push"}
                or run.get("status") not in {"queued", "waiting", "requested", "pending", "in_progress"}
                or run["id"] in selected_run_ids
            ):
                continue
            if run["event"] == "push":
                if run.get("head_branch") != pull.get("headRefName"):
                    continue
            else:
                if not pull_association_matches(run.get("pull_requests"), pull, head):
                    return None
            if run.get("status") != "in_progress":
                return None
            details = self.api(f"actions/runs/{run['id']}")
            if (
                not isinstance(details, dict)
                or details.get("id") != run["id"]
                or details.get("head_sha") != head
                or details.get("event") != run["event"]
                or details.get("status") != "in_progress"
                or type(details.get("run_attempt")) is not int
            ):
                return None
            jobs = self.complete_api_rows(f"actions/runs/{run['id']}/jobs", "jobs")
            if not jobs:
                return None
            job_ids = [job.get("id") for job in jobs]
            if (
                any(type(job_id) is not int or job_id < 1 for job_id in job_ids)
                or len(set(job_ids)) != len(job_ids)
            ):
                return None
            for job in jobs:
                status = job.get("status")
                if (
                    job.get("run_id") != run["id"]
                    or job.get("run_attempt") != details["run_attempt"]
                    or job.get("head_sha") != head
                    or status not in {"in_progress", "completed"}
                ):
                    return None
        return frozenset(families)

    def main_failed(self, sha: str) -> bool:
        data = self.api("actions/runs", branch="main", event="push", head_sha=sha, per_page=30)
        ci = next((row for row in data["workflow_runs"] if row["name"] == "CI"), None)
        if not ci or ci["head_sha"] != sha:
            return False
        if ci["conclusion"] in {"failure", "timed_out"}:
            return True
        if ci["status"] != "in_progress":
            return False
        jobs = self.api(f"actions/runs/{int(ci['id'])}/jobs", per_page=100)
        return any(
            job["conclusion"] in {"failure", "timed_out"}
            and job["name"] in {"Repo-wide metadata contracts", "CI push gate"}
            for job in jobs["jobs"]
        )

    def refs(self, branch: str | None = None) -> dict[str, str]:
        patterns = [f"refs/heads/{branch}"] if branch is not None else []
        lines = self.run(["git", "ls-remote", "--heads", "origin", *patterns]).splitlines()
        refs = {}
        for line in lines:
            sha, ref = line.split("\t")
            if not SHA.fullmatch(sha) or not ref.startswith("refs/heads/"):
                raise QueueError("Git returned an invalid branch listing")
            refs[ref.removeprefix("refs/heads/")] = sha
        return refs

    def github_head(self, branch: str) -> str:
        sha = self.api(f"git/ref/heads/{branch}")["object"]["sha"]
        if not SHA.fullmatch(sha):
            raise QueueError(f"GitHub returned an invalid SHA for {branch}")
        return sha

    def merge_event(self, number: int, sha: str, main: str) -> MergeEvent:
        """Verify the named PR's exact merge commit is present on actual main."""
        pull = self.api(f"pulls/{number}")
        if not isinstance(pull, dict) or type(pull.get("number")) is not int or pull["number"] != number:
            raise QueueError("GitHub did not return the requested merge event")
        merged_sha = pull.get("merge_commit_sha")
        base = pull.get("base")
        merged_at = pull.get("merged_at")
        if not isinstance(base, dict) or base.get("ref") != "main" or not merged_at:
            raise QueueError("the admission PR is not confirmed merged into main")
        if merged_sha != sha or not SHA.fullmatch(merged_sha or ""):
            raise QueueError("the admission merge SHA differs from GitHub")
        try:
            instant = datetime.fromisoformat(merged_at)
        except (TypeError, ValueError) as error:
            raise QueueError("GitHub returned an invalid merge timestamp") from error
        if instant.tzinfo is None:
            raise QueueError("GitHub returned a timezone-free merge timestamp")
        if not self.ancestor(sha, main):
            raise QueueError("the admission merge is not an ancestor of current main")
        return MergeEvent(number, sha, instant.astimezone(UTC))

    def merged_head(self, number: int, head: str) -> None:
        if not self.git_test("rev-parse", "--verify", "--quiet", f"{head}^{{commit}}"):
            self.run([
                "git", "fetch", "--no-tags", "--no-recurse-submodules", "--no-write-fetch-head",
                "origin", f"refs/pull/{number}/head",
            ])
            self.run(["git", "cat-file", "-e", f"{head}^{{commit}}"])

    def objects(self, refs: dict[str, str], branches: Sequence[str]) -> None:
        self.run([
            "git", "fetch", "--no-tags", "--no-recurse-submodules", "--no-write-fetch-head",
            "origin", *(f"refs/heads/{branch}" for branch in branches),
        ])
        for branch in branches:
            self.run(["git", "cat-file", "-e", f"{refs[branch]}^{{commit}}"])

    def git_test(self, *args: str) -> bool:
        try:
            self.run(["git", *args])
        except subprocess.CalledProcessError as error:
            if error.returncode != 1:
                raise
            return False
        return True

    def mergeable(self, left: str, right: str) -> bool:
        return self.git_test("-c", "merge.renormalize=false", "merge-tree", "--write-tree", left, right)

    def ancestor(self, left: str, right: str) -> bool:
        return self.git_test("merge-base", "--is-ancestor", left, right)

    def read_commits(self, main: str, head: str) -> set[str]:
        return set(self.run(["git", "rev-list", f"{main}..{head}"]).splitlines())

    def warehouse_parent(self, main: str, request: Request) -> tuple[str, str] | None:
        trailers = self.run([
            "git", "log",
            (
                "--format=%(trailers:key=Warehouse-Branch,valueonly,separator=%x2C)%x09"
                "%(trailers:key=Warehouse-Parent,valueonly,separator=%x2C)"
            ),
            f"{main}..{request.head}",
        ])
        parents = set()
        for line in trailers.splitlines():
            branch, _, value = line.partition("\t")
            if branch == request.branch:
                parents.add(value)
        if not parents:
            return None
        if len(parents) != 1:
            raise QueueError(f"ambiguous Warehouse-Parent on {request.branch}")
        branch, _, sha = parents.pop().partition("@")
        if not valid_branch(branch) or not SHA.fullmatch(sha):
            raise QueueError(f"invalid Warehouse-Parent on {request.branch}")
        return branch, sha

    def shared_unpublished(self, main: str, left: str, right: str) -> bool:
        bases = self.run(["git", "merge-base", "--all", left, right]).splitlines()
        return any(not self.ancestor(base, main) for base in bases)

    def marked_private(self, main: str, head: str) -> bool:
        marked = self.run([
            "git", "log", "-i", "-E", "--grep=^[[:space:]]*Warehouse-Private:[[:space:]]*yes",
            "--format=%H", f"{main}..{head}",
        ])
        notes = self.run(["git", "notes", "--ref=warehouse-private", "list"])
        return bool(marked) or any(self.ancestor(row.split()[1], head) for row in notes.splitlines())


def merged_dependency(
    history: list[dict], reader: Reader, main: str, recorded: set[str] | None = None,
) -> str | None:
    for pull in history:
        if not pull["merged_at"] or pull["base"]["ref"] != "main":
            continue
        squash = pull["merge_commit_sha"]
        if not SHA.fullmatch(squash or ""):
            raise QueueError("a merged dependency has no verified squash SHA")
        if not reader.git_test("rev-parse", "--verify", "--quiet", f"{squash}^{{commit}}") or not reader.ancestor(
            squash, main
        ):
            continue
        if recorded is not None:
            head = pull["head"]["sha"]
            if not SHA.fullmatch(head or ""):
                raise QueueError("a merged dependency has no verified head SHA")
            reader.merged_head(int(pull["number"]), head)
            if not all(reader.ancestor(sha, head) for sha in recorded):
                continue
        return squash
    return None


def capacity(reader: Reader, now: datetime, queue: Queue, pulls: list[dict]) -> dict:
    return capacity_for_slot(reader, now, queue, pulls, queue.slot_used)


def capacity_for_slot(
    reader: Reader, now: datetime, queue: Queue, pulls: list[dict], slot_used: bool,
) -> dict:
    queued, running = reader.run_count("queued", now), reader.run_count("in_progress", now)
    tracked = set(queue.releases.values()) | queue.update_slots
    waiting = sorted(p["number"] for p in pulls if p["number"] in tracked and check_waiting(p))
    return {
        "queued": queued, "running": running,
        "waiting_prs": waiting,
        "reasons": gate_reasons(queued, running, len(pulls), waiting, slot_used),
    }


def candidate_runner_blockers(
    reader: Reader, pulls: list[dict], tracked_numbers: set[int],
    footprint: RunnerFootprint | None, main: str,
) -> list[str]:
    """Keep queued work only when it overlaps this exact reviewed footprint."""
    waiting = [pull for pull in pulls if pull["number"] in tracked_numbers and check_waiting(pull)]
    if not waiting:
        return []
    if footprint is None:
        return ["runner footprint proof is missing for this exact candidate head"]
    if footprint.main != main:
        return ["runner footprint proof is not anchored to current main"]
    blockers = []
    for pull in waiting:
        families = reader.queued_runner_families(pull)
        if families is None:
            blockers.append(f"queued runner family is unknown for tracked PR #{pull['number']}")
            continue
        overlap = footprint.families & families
        if overlap:
            blockers.append(
                f"queued {', '.join(sorted(overlap))} runner work on tracked PR #{pull['number']}"
            )
    return blockers


def capacity_reasons_for_candidate(
    gate: dict, reader: Reader, pulls: list[dict], tracked_numbers: set[int],
    footprint: RunnerFootprint | None, branch: str, head: str, main: str,
) -> list[str]:
    """Apply runner overlap to the one existing queued-check reason only.

    This is shared by ordinary planning and exact reviewed update-push checks;
    every global limit remains exactly as reported by `capacity_for_slot`.
    """
    reasons = list(gate["reasons"])
    if footprint is not None and (footprint.branch, footprint.head, footprint.main) != (branch, head, main):
        waiting = [reason for reason in reasons if reason.startswith("queued or unreported checks on ")]
        return [reason for reason in reasons if reason not in waiting] + [
            "runner footprint proof does not match the exact candidate branch, head, and main"
        ]
    waiting = next((reason for reason in reasons if reason.startswith(
        "queued or unreported checks on "
    )), None)
    if waiting is None:
        return reasons
    expected_waiting = sorted(
        pull["number"] for pull in pulls
        if pull["number"] in tracked_numbers and check_waiting(pull)
    )
    if gate.get("waiting_prs") != expected_waiting:
        return reasons
    reasons.remove(waiting)
    return reasons + candidate_runner_blockers(reader, pulls, tracked_numbers, footprint, main)


def merge_event_spent(queue: Queue, event: MergeEvent) -> bool:
    """Tagged receipts spend one event; untagged later receipts spend it conservatively."""
    ledger_sha = queue.merge_triggers_by_pr.get(event.number)
    if ledger_sha is not None and ledger_sha != event.sha:
        raise QueueError("Merge-trigger SHA conflicts with the verified GitHub merge")
    return ledger_sha is not None or (event.number, event.sha) in queue.merge_triggers or any(
        receipt >= event.merged_at and trigger is None
        for receipt, trigger in queue.slot_receipts
    )


def verify_admission_event(reader: Reader, main: str, requested: tuple[int, str]) -> MergeEvent:
    """Reject pre-cutover merges and bind the credit to exact GitHub merge data."""
    baseline = reader.merge_event(*ACTIVATION_MERGE, main)
    event = reader.merge_event(*requested, main)
    if event.number == baseline.number and event.sha == baseline.sha:
        return event
    if event.merged_at < baseline.merged_at:
        raise QueueError("the admission merge predates the #23720 activation baseline")
    if event.sha == baseline.sha or not reader.ancestor(baseline.sha, event.sha):
        raise QueueError("the admission merge is not after the #23720 activation baseline")
    return event


def active_heads(pulls: list[dict], tracked: set[int]) -> dict[str, str]:
    return {
        p["headRefName"]: p["headRefOid"] for p in pulls
        if p["number"] in tracked and (p.get("autoMergeRequest") or check_waiting(p) or any(
            (check.get("status") or check.get("state")) == "IN_PROGRESS"
            for check in (p.get("statusCheckRollup") or [])
        ))
    }


def pull_heads(pulls: list[dict], tracked: set[int]) -> dict:
    return {
        p["number"]: (p["headRefName"], p["headRefOid"], p["isCrossRepository"], p.get("isDraft"),
                      p.get("baseRefName"), bool(p.get("autoMergeRequest")),
                      tuple((row.get("status"), row.get("state"), row.get("detailsUrl"), row.get("name"))
                            for row in (p.get("statusCheckRollup") or [])) if p["number"] in tracked else None)
        for p in pulls
    }


def plan(
    reader: Reader, now: datetime, priority: str = "", limit: int = 3,
    owners: dict[int, str] | None = None, *, preview: bool = False,
    holds: dict[str, str] | None = None, clock: Callable[[], datetime] | None = None,
    after_merge: tuple[int, str] | None = None,
    runner_footprints: Sequence[RunnerFootprint] | None = None,
) -> dict:
    """Return a ranked set that can proceed in parallel without Git conflicts."""
    queue = read_queue(reader.comments(), now, tick_based=after_merge is None)
    pulls = reader.open_pulls()
    refs = reader.refs()
    main = refs.get("main")
    if main is None or main != reader.github_head("main"):
        raise QueueError("could not verify main")
    released_numbers = set(queue.releases.values())
    tracked_numbers = released_numbers | queue.update_slots
    tracked = [p for p in pulls if p["number"] in tracked_numbers]
    event = None
    if after_merge is None:
        gate = capacity(reader, now, queue, pulls)
        gate["reasons"].append("merge-trigger admission requires --after-merge")
    else:
        reader.objects(refs, ["main"])
        event = verify_admission_event(reader, main, after_merge)
        spent = merge_event_spent(queue, event)
        gate = capacity_for_slot(reader, now, queue, pulls, spent)
        if spent:
            gate["reasons"][-1] = f"verified merge #{event.number} has already funded a release"
    same_repo = [p for p in pulls if not p["isCrossRepository"]]
    open_branches = {p["headRefName"] for p in same_repo}
    open_counts = Counter()
    for pull in tracked:
        branch, number = pull["headRefName"], pull["number"]
        if number in released_numbers:
            request = queue.requests.get(branch)
            name = (owners or {}).get(number, request.requester if request else "")
            if not name:
                raise QueueError(f"provide the requester for coordinator PR #{number} with --owner")
            open_counts[name] += 1

    eligible = [r for r in queue.requests.values() if r.branch not in open_branches and r.branch not in queue.releases]
    first = {}
    for r in eligible:
        first[r.requester] = min(first.get(r.requester, r.first), r.first)
    if priority:
        if not any(f"{r.branch}@{r.head}" == priority for r in eligible):
            raise QueueError("the priority repair is not a current waiting request")
        if not reader.main_failed(main):
            raise QueueError("current main has no confirmed failed CI run for the priority repair")
    eligible.sort(key=lambda r: (
        f"{r.branch}@{r.head}" != priority, open_counts[r.requester], first[r.requester], r.first, r.comment,
    ))
    ready, blocked = [], []
    preview_only = preview or after_merge is None
    waiting_reason = next((reason for reason in gate["reasons"] if reason.startswith(
        "queued or unreported checks on "
    )), None)
    non_runner_reasons = [reason for reason in gate["reasons"] if reason != waiting_reason]
    if non_runner_reasons and not preview_only:
        return {
            "main": main, "next": None, "eligible": [], "blocked": [],
            "waiting_requests": len(eligible), "unexamined": len(eligible),
            "gate": gate,
            "admission_event": admission_record(event),
        }
    if waiting_reason and not preview_only and not runner_footprints:
        return {
            "main": main, "next": None, "eligible": [], "blocked": [],
            "waiting_requests": len(eligible), "unexamined": len(eligible),
            "gate": gate,
            "admission_event": admission_record(event),
        }

    initial_active = active_heads(pulls, tracked_numbers)
    active = initial_active.copy()
    if any(refs.get(branch) != head for branch, head in active.items()):
        raise QueueError("a tracked PR head changed during the read")
    reader.objects(refs, ["main", *active])
    histories: dict[str, list[dict]] = {}
    known = queue.previous_heads.copy()
    for pull in same_repo:
        branch, head = pull["headRefName"], pull["headRefOid"]
        if valid_branch(branch) and SHA.fullmatch(head):
            known[branch] = known.get(branch, set()) | {head}

    def history(branch: str) -> list[dict]:
        if branch not in histories:
            histories[branch] = reader.history(branch)
        return histories[branch]

    for request in eligible:
        hold_reason = (holds or {}).get(f"{request.branch}@{request.head}")
        if hold_reason is not None:
            blocked.append({
                "branch": request.branch, "head": request.head,
                "reason": hold_reason, "held": True,
            })
            continue
        if len(ready) == limit:
            continue
        why = preflight(request, refs, main, known, active, reader, history)
        if why:
            blocked.append({"branch": request.branch, "reason": why})
            continue
        if runner_footprints:
            proof = next((item for item in runner_footprints if (
                item.branch, item.head, item.main
            ) == (request.branch, request.head, main)), None)
            candidate_reasons = capacity_reasons_for_candidate(
                gate, reader, pulls, tracked_numbers, proof, request.branch, request.head, main
            )
            runner_reasons = [reason for reason in candidate_reasons if reason not in non_runner_reasons]
            if runner_reasons:
                blocked.append({
                    "branch": request.branch, "head": request.head,
                    "reason": "; ".join(runner_reasons),
                })
                continue
        ready.append({
            "branch": request.branch, "head": request.head, "title": request.title,
            "requester": request.requester, "comment": request.comment,
            "priority": f"{request.branch}@{request.head}" == priority,
        })
        active[request.branch] = request.head
    if ready and waiting_reason and runner_footprints:
        gate["reasons"].remove(waiting_reason)
    if reader.refs("main").get("main") != main or reader.github_head("main") != main:
        raise QueueError("main moved during planning")
    for item in ready:
        branch, head = item["branch"], item["head"]
        if reader.refs(branch).get(branch) != head or reader.github_head(branch) != head:
            raise QueueError("a selected head moved during planning")
    if ready and not gate["reasons"]:
        current_time = clock() if clock else now
        if after_merge is None and release_tick(current_time) != release_tick(now):
            raise QueueError("the release tick changed during planning")
        fresh_queue = read_queue(reader.comments(), current_time, tick_based=after_merge is None)
        fresh_pulls = reader.open_pulls()
        fresh_event = None
        spent = False
        if after_merge is not None:
            fresh_event = verify_admission_event(reader, main, after_merge)
            if fresh_event != event:
                raise QueueError("the admission merge changed during planning")
            spent = merge_event_spent(fresh_queue, fresh_event)
        if fresh_queue != queue or pull_heads(fresh_pulls, tracked_numbers) != pull_heads(pulls, tracked_numbers):
            raise QueueError("the queue or open PRs changed during planning")
        if after_merge is None:
            gate = capacity(reader, current_time, fresh_queue, fresh_pulls)
        else:
            gate = capacity_for_slot(reader, current_time, fresh_queue, fresh_pulls, spent)
            if spent:
                gate["reasons"][-1] = f"verified merge #{fresh_event.number} has already funded a release"
        if not gate["reasons"] and active_heads(fresh_pulls, tracked_numbers) != initial_active:
            raise QueueError("the PRs with running checks changed during planning")
        if ready and runner_footprints and waiting_reason:
            for item in ready:
                request = next(r for r in eligible if (r.branch, r.head) == (item["branch"], item["head"]))
                proof = next((candidate for candidate in runner_footprints if (
                    candidate.branch, candidate.head, candidate.main
                ) == (request.branch, request.head, main)), None)
                original_global = [reason for reason in gate["reasons"] if not reason.startswith(
                    "queued or unreported checks on "
                )]
                fresh_candidate = capacity_reasons_for_candidate(
                    gate, reader, fresh_pulls, tracked_numbers, proof,
                    request.branch, request.head, main,
                )
                if [reason for reason in fresh_candidate if reason not in original_global]:
                    raise QueueError("queued runner evidence changed during final recheck")
            if waiting_reason:
                gate["reasons"] = [reason for reason in gate["reasons"] if not reason.startswith(
                    "queued or unreported checks on "
                )]
            post_runner_queue = read_queue(
                reader.comments(), current_time, tick_based=after_merge is None
            )
            post_runner_pulls = reader.open_pulls()
            if post_runner_queue != fresh_queue or pull_heads(
                post_runner_pulls, tracked_numbers
            ) != pull_heads(fresh_pulls, tracked_numbers):
                raise QueueError("the queue or open PRs changed during runner verification")
            post_runner_refs = reader.refs()
            if post_runner_refs.get("main") != main or reader.github_head("main") != main:
                raise QueueError("main moved during runner verification")
            for item in ready:
                branch, head = item["branch"], item["head"]
                if post_runner_refs.get(branch) != head or reader.github_head(branch) != head:
                    raise QueueError("a selected head moved during runner verification")
            if after_merge is None:
                post_runner_gate = capacity(reader, current_time, post_runner_queue, post_runner_pulls)
            else:
                post_runner_gate = capacity_for_slot(
                    reader, current_time, post_runner_queue, post_runner_pulls, spent
                )
            if any(not reason.startswith("queued or unreported checks on ")
                   for reason in post_runner_gate["reasons"]):
                raise QueueError("global capacity changed during runner verification")
            gate = post_runner_gate
            if waiting_reason and runner_footprints:
                gate["reasons"] = [reason for reason in gate["reasons"] if not reason.startswith(
                    "queued or unreported checks on "
                )]
        if reader.github_head("main") != main:
            raise QueueError("main moved during planning")
        if after_merge is None and not gate["reasons"] and clock and release_tick(clock()) != release_tick(now):
            raise QueueError("the release tick changed during the final recheck")
    return {
        "main": main, "next": ready[0] if ready and not gate["reasons"] else None,
        "eligible": ready, "blocked": blocked,
        "waiting_requests": len(eligible), "unexamined": len(eligible) - len(ready) - len(blocked),
        "gate": gate,
        "admission_event": admission_record(event),
    }


def admission_record(event: MergeEvent | None) -> dict | None:
    """Give the coordinator the exact marker to include in a spending receipt."""
    if event is None:
        return None
    return {
        "pull_request": event.number,
        "merge_sha": event.sha,
        "merged_at": event.merged_at.isoformat(),
        "receipt_marker": f"Merge-trigger: #{event.number}@{event.sha}",
    }


def preflight(
    request: Request, refs: dict[str, str], main: str, known: dict[str, set[str]],
    active: dict[str, str], reader: Reader, history: Callable[[str], list[dict]],
) -> str | None:
    if not request.title or not SHA.fullmatch(request.head) or not request.reviewed():
        return "missing title or exact-head review"
    if refs.get(request.branch) != request.head:
        return "reviewed head differs from origin"
    if any(not valid_branch(branch) for branch in request.after):
        return "invalid dependency list"
    if any(
        row["state"] == "open" or row["merged_at"] or row["head"]["sha"] == request.head
        for row in history(request.branch)
    ):
        return "branch or head already has a PR"
    for branch in request.after:
        if merged_dependency(history(branch), reader, main) is None:
            return f"waiting for {branch} to merge"
    reader.objects(refs, [request.branch])
    commits = reader.read_commits(main, request.head)
    if not commits:
        return "no commits outside main"
    if reader.marked_private(main, request.head):
        return "warehouse history is marked private"
    try:
        parent = reader.warehouse_parent(main, request)
    except QueueError as error:
        return str(error)
    if parent is not None:
        branch, sha = parent
        if not reader.git_test("rev-parse", "--verify", "--quiet", f"{sha}^{{commit}}") or not reader.ancestor(
            sha, request.head
        ):
            return f"recorded warehouse parent {branch} is outside the reviewed history"
        if branch != "main":
            merged = merged_dependency(history(branch), reader, main, {sha})
            if merged is None:
                return f"waiting for warehouse parent {branch} to merge at the recorded revision"
            if not reader.ancestor(merged, request.head):
                return f"restack onto the squash of {branch}"
    for branch, heads in sorted(known.items()):
        inherited = commits.intersection(heads)
        if branch == request.branch or not inherited:
            continue
        merged = merged_dependency(history(branch), reader, main, inherited)
        if merged is None:
            return f"contains unmerged history from {branch}"
        if not reader.ancestor(merged, request.head):
            return f"restack onto the squash of {branch}"
    if not reader.mergeable(main, request.head):
        return "merge conflict with main"
    for branch, head in active.items():
        if reader.shared_unpublished(main, head, request.head):
            return f"shares unreleased history with {branch}"
        if not reader.mergeable(head, request.head):
            return f"would conflict with parallel work on {branch}"
    return None


def arguments(argv: Sequence[str] | None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--main-fix", default="", metavar="BRANCH@SHA")
    parser.add_argument(
        "--after-merge", type=parse_merge_event, metavar="PR@FULL_MERGE_SHA",
        help="use one verified post-activation merge into main as an admission credit",
    )
    parser.add_argument("--limit", type=int, default=3, help="maximum mutually independent choices")
    parser.add_argument("--preview", action="store_true", help="show candidates even while the gate is closed")
    parser.add_argument(
        "--hold", action="append", default=[], type=parse_hold,
        metavar="BRANCH@FULL_SHA=REASON",
        help="block only this exact reviewed head while leaving independent choices available",
    )
    parser.add_argument(
        "--runner-footprint", action="append", default=[], type=parse_runner_footprint,
        metavar="BRANCH@FULL_HEAD@FULL_MAIN=ubuntu,windows,macos",
        help="reviewed full-workflow runner-family proof, anchored to this exact head and main",
    )
    parser.add_argument("--owner", action="append", default=[], metavar="PR=REQUESTER",
                        help="identify the owner of an older release without a matching request")
    args = parser.parse_args(argv)
    if args.limit < 1 or args.limit > 20:
        parser.error("--limit must be between 1 and 20")
    if args.main_fix:
        branch, _, sha = args.main_fix.partition("@")
        if not valid_branch(branch) or not SHA.fullmatch(sha):
            parser.error("--main-fix requires BRANCH@FULL_SHA")
    owners = {}
    for value in args.owner:
        number, _, name = value.partition("=")
        if not number.isdecimal() or not name:
            parser.error("--owner requires PR=REQUESTER")
        owners[int(number)] = name
    args.owner = owners
    holds = {}
    for branch, head, reason in args.hold:
        target = f"{branch}@{head}"
        if target in holds:
            parser.error("--hold may name each exact branch and SHA only once")
        holds[target] = reason
    args.hold = holds
    footprints = {}
    for footprint in args.runner_footprint:
        key = (footprint.branch, footprint.head, footprint.main)
        if key in footprints:
            parser.error("--runner-footprint may name each exact branch, head, and main only once")
        footprints[key] = footprint
    args.runner_footprint = list(footprints.values())
    return args


def command_output(command: list[str]) -> str:
    return subprocess.run(
        command, cwd=Path(__file__).resolve().parents[2], capture_output=True,
        encoding="utf-8", check=True, timeout=120,
        env={**os.environ, "GIT_NO_REPLACE_OBJECTS": "1"},
    ).stdout


def main(
    argv: Sequence[str] | None = None, *, run: Callable[[list[str]], str] = command_output,
    now: datetime | None = None,
) -> int:
    args = arguments(argv)
    try:
        # merge-tree can call locally installed merge drivers. A planner running
        # against contributed refs must not invoke a driver from configuration.
        reader = Reader(run)
        if reader.git_test("config", "--get-regexp", r"^merge\..*\.driver$"):
            raise QueueError("external Git merge drivers are configured")
        def clock() -> datetime:
            return now or datetime.now(UTC)

        document = plan(
            reader, clock(), args.main_fix, args.limit, args.owner,
            preview=args.preview, holds=args.hold, clock=clock, after_merge=args.after_merge,
            runner_footprints=args.runner_footprint,
        )
    except (QueueError, OSError, KeyError, TypeError, ValueError, subprocess.SubprocessError) as error:
        reason = str(error) if isinstance(error, QueueError) else type(error).__name__
        print(json.dumps({"next": None, "gate": {"reasons": [reason]}}))
        return 2
    print(json.dumps(document, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
