"""The fake runner's collaborators.

Each one stands in for a piece of GitHub that can fail.  They are ordinary
objects handed to the simulator, so a test injects a fault by configuring a
fake, never by patching the simulator (CI-S16).
"""

from __future__ import annotations

from collections.abc import Mapping
from dataclasses import dataclass, field

# Statuses a step can be told to end with.
SUCCESS = "success"
FAILURE = "failure"
HANG = "hang"  # never returns; only a timeout ends it
RUNNER_LOST = "runner_lost"  # the machine disappears mid-step
CANCEL_RUN = "cancel_run"  # someone presses "Cancel workflow" during the step
JOB_TIMEOUT = "job_timeout"  # the job's time runs out during this step
STATUSES = (SUCCESS, FAILURE, HANG, RUNNER_LOST, CANCEL_RUN, JOB_TIMEOUT)

# Documented: "Up to 100 jobs or workflow runs can be `pending` in the
# concurrency group" when `queue: max` is set.
QUEUE_LIMIT = 100
# Documented (Actions limits, "Workflow run time"): a run is cancelled after
# 35 days, a period that "includes execution duration, and time spent on
# waiting".  No queue-time limit is listed for GitHub-hosted runners.
RUN_LIMIT_MINUTES = 35 * 24 * 60.0
# Documented (re-running workflows): "up to 30 days after its initial run",
# and "a maximum of 50 times".
RERUN_WINDOW_MINUTES = 30 * 24 * 60.0
MAX_RERUNS = 50


@dataclass(frozen=True)
class StepCall:
    """What the executor is told about the step it is asked to run."""

    run_id: str
    attempt: int
    job: str
    index: int
    name: str
    labels: frozenset[str]


@dataclass(frozen=True)
class StepResult:
    status: str = SUCCESS
    minutes: float = 1.0
    wants_write: bool = False  # the step tries to push with the job's token
    empty_output: bool = False  # a build that "succeeds" and produces nothing

    def __post_init__(self) -> None:
        if self.status not in STATUSES:
            raise ValueError(f"unknown step status {self.status!r}")
        if not 0 <= self.minutes <= 100_000:
            raise ValueError("step minutes out of range")


@dataclass(frozen=True)
class Rule:
    """Make matching steps behave as ``result``.

    ``None`` in a selector means "any".  ``label`` may be a step kind, a flag
    (``install``, ``build``, ``check-dist``), a step name or a step id.
    """

    result: StepResult
    label: str | None = None
    job: str | None = None
    index: int | None = None
    run_id: str | None = None
    attempt: int | None = None

    def applies(self, call: StepCall) -> bool:
        return (
            self.job in (None, call.job)
            and self.index in (None, call.index)
            and self.run_id in (None, call.run_id)
            and self.attempt in (None, call.attempt)
            and (self.label is None or self.label in call.labels)
        )


@dataclass(frozen=True)
class ScriptedExecutor:
    """First matching rule wins; otherwise the step succeeds in one minute."""

    rules: tuple[Rule, ...] = ()

    def execute(self, call: StepCall) -> StepResult:
        for rule in self.rules:
            if rule.applies(call):
                return rule.result
        return StepResult()


@dataclass(frozen=True)
class RunnerPool:
    """How long a job waits for a runner before it starts.

    ``starved`` names jobs that are never given one (``"run/job"``, or just
    ``"run"`` for all its jobs).  ``timeout-minutes`` does not cover this wait:
    it limits how long a job *runs*.
    """

    starved: frozenset[str] = frozenset()

    def wait(self, run_id: str, job_id: str) -> float | None:
        """Minutes until a runner is assigned, or None for never."""
        if run_id in self.starved or f"{run_id}/{job_id}" in self.starved:
            return None
        return 0.0


@dataclass
class VirtualClock:
    """Minutes since the start of the scenario.  It never goes backwards."""

    now: float = 0.0

    def advance_to(self, moment: float) -> None:
        self.now = max(self.now, moment)


@dataclass(frozen=True)
class Content:
    """A built site, with the history that says whether it may be published."""

    sha: str
    seq: int  # position of the commit on the branch; larger is newer
    ref: str
    run_id: str
    built: bool  # the build step succeeded
    checked: bool  # check-dist succeeded on this very output
    partial: bool  # the build did not finish, so files may be missing


@dataclass
class ArtifactStore:
    """Artifacts live inside one run and expire.

    ``lost`` names artifacts the service has dropped: they upload fine and
    cannot be downloaded.  ``taken`` names artifacts that already exist, so an
    upload of that name collides.

    The docs do not say whether a re-run may upload a name an earlier attempt
    used.  ``rerun_replaces`` picks an answer; scenarios should try both.
    """

    lost: frozenset[str] = frozenset()
    taken: frozenset[str] = frozenset()
    rerun_replaces: bool = False
    attempts: dict[tuple[str, str], int] = field(default_factory=dict)
    stored: dict[tuple[str, str], tuple[Content, float]] = field(default_factory=dict)

    def upload(
        self,
        run_id: str,
        name: str,
        content: Content,
        now: float,
        retention_days: float,
        overwrite: bool = False,
        attempt: int = 1,
    ) -> str:
        """Return ``""`` on success, or the reason for failure."""
        key = (run_id, name)
        if self.rerun_replaces and self.attempts.get(key, attempt) < attempt:
            overwrite = True
        if not overwrite and (key in self.stored or name in self.taken):
            return "an artifact with this name already exists"
        self.stored[key] = (content, now + retention_days * 24 * 60)
        self.attempts[key] = attempt
        return ""

    def download(
        self, run_id: str, name: str, now: float
    ) -> tuple[Content | None, str]:
        if name in self.lost or (run_id, name) not in self.stored:
            return None, "artifact not found"
        content, expires = self.stored[(run_id, name)]
        if now >= expires:
            return None, "artifact expired"
        return content, ""


@dataclass(frozen=True)
class PushFault:
    """What goes wrong with one push.  ``run_id=None`` hits every push.

    kind: ``forbidden`` (403), ``network_before`` (ref not updated),
    ``network_after`` (ref updated, reply lost) or ``competing_writer``
    (someone else moves the branch between our clone and our push).
    """

    kind: str
    run_id: str | None = None
    attempt: int | None = None

    def __post_init__(self) -> None:
        kinds = ("forbidden", "network_before", "network_after", "competing_writer")
        if self.kind not in kinds:
            raise ValueError(f"unknown push fault {self.kind!r}")


@dataclass
class GhPagesRemote:
    """A ``gh-pages`` branch whose only update is an atomic compare-and-swap.

    A push names the head it was built on.  If the branch has moved, the whole
    push is rejected; there is no state where half of it landed.  The pinned
    ``peaceiris/actions-gh-pages`` pushes once, with no retry or rebase, so a
    rejection fails the step.
    """

    faults: tuple[PushFault, ...] = ()
    head: int = 0
    site: dict[str, Content] = field(default_factory=dict)

    def clone(self) -> int:
        return self.head

    def fault_for(self, run_id: str, attempt: int) -> str:
        for fault in self.faults:
            if fault.run_id in (None, run_id) and fault.attempt in (None, attempt):
                return fault.kind
        return ""

    def push(
        self, base: int, updates: Mapping[str, Content], run_id: str, attempt: int = 1
    ) -> tuple[bool, str]:
        """Return (did the ref move, error)."""
        fault = self.fault_for(run_id, attempt)
        if fault == "forbidden":
            return False, "403: the token may not push"
        if fault == "network_before":
            return False, "network failure before the ref was updated"
        if fault == "competing_writer":
            self.head += 1
        if base != self.head:
            return False, "rejected: non-fast-forward"
        self.site.update(updates)
        self.head += 1
        if fault == "network_after":
            return True, "network failure after the ref was updated"
        return True, ""


@dataclass
class ConcurrencyController:
    """GitHub's concurrency groups.

    Members are runs (workflow-level groups) or ``run/job`` (job-level).
    Documented: at most one member of a group is running.  By default one more
    may be pending and "will be canceled" when a newer one arrives.  With
    ``queue: max`` up to 100 may be pending, started first-in-first-out by the
    time each began waiting, but "ordering is not guaranteed".

    Past the limit the reference page says extra runs "are canceled", the
    limits page says they "will be rejected", and the observed runs concluded
    as failed with no jobs.  ``rejected_conclusion`` defaults to the observed
    one; all three are non-success.

    ``refuse`` lists runs the platform fails outright before any job starts.
    That reproduces an observed failure whose cause is unknown.
    ``newest_first`` flips the start order, to show what depends on it.
    """

    newest_first: bool = False
    rejected_conclusion: str = "failure"
    queue_limit: int = QUEUE_LIMIT
    refuse: frozenset[str] = frozenset()
    running: dict[str, str] = field(default_factory=dict)
    pending: dict[str, list[str]] = field(default_factory=dict)

    def submit(
        self, group: str, run_id: str, cancel_in_progress: bool, queue_max: bool
    ) -> tuple[str, list[str], str]:
        """Return (start|wait|reject, waiting runs to cancel, run to interrupt)."""
        if group not in self.running:
            self.running[group] = run_id
            return "start", [], ""
        waiting = self.pending.setdefault(group, [])
        dropped: list[str] = []
        if queue_max:
            if len(waiting) >= self.queue_limit:
                return "reject", [], ""
        else:
            dropped, waiting[:] = list(waiting), []
        waiting.append(run_id)
        return "wait", dropped, self.running[group] if cancel_in_progress else ""

    def finish(self, group: str, run_id: str) -> str:
        """Release the group; return the run that may start now, or ``""``."""
        if self.running.get(group) != run_id:
            waiting = self.pending.get(group, [])
            if run_id in waiting:
                waiting.remove(run_id)
            return ""
        del self.running[group]
        waiting = self.pending.get(group, [])
        if not waiting:
            return ""
        following = waiting.pop(-1 if self.newest_first else 0)
        self.running[group] = following
        return following
