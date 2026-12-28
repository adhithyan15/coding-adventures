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
    files: tuple[tuple[str, str], ...] = ()  # (name, blob) pairs it consists of


@dataclass
class MainBranch:
    """Where ``main`` points.  The re-run check asks this (``git ls-remote``)."""

    sha: str = ""
    seq: int = 0

    def advance(self, sha: str, seq: int) -> None:
        """A commit landed.  An older position never moves the branch back."""
        if seq >= self.seq:
            self.sha, self.seq = sha, seq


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
        taken = name in self.taken or "*" in self.taken
        if not overwrite and (key in self.stored or taken):
            return "an artifact with this name already exists"
        self.stored[key] = (content, now + retention_days * 24 * 60)
        self.attempts[key] = attempt
        return ""

    def download(
        self, run_id: str, name: str, now: float
    ) -> tuple[Content | None, str]:
        gone = name in self.lost or "*" in self.lost
        if gone or (run_id, name) not in self.stored:
            return None, "artifact not found"
        content, expires = self.stored[(run_id, name)]
        if now >= expires:
            return None, "artifact expired"
        return content, ""


PUSH_FAULTS = (
    "clone_failure",  # the clone does not happen
    "forbidden",  # 403: the ref is not updated
    "network_before",  # the push fails, the ref is not updated
    "network_after",  # the ref is updated, the reply is lost
    "competing_writer",  # someone writes another directory before our push
    "competing_same",  # someone writes *our* directory before our push
    "writer_after_push",  # someone writes another directory after our push
    "fetch_failure",  # the fetch after a failed push fails too
)


@dataclass(frozen=True)
class PushFault:
    """What goes wrong on the server.  ``None`` in a selector means "any".

    ``push`` is the number of the push inside one publish step, from 1.  The
    clone happens before any push, so ``clone_failure`` ignores it.
    """

    kind: str
    run_id: str | None = None
    attempt: int | None = None
    push: int | None = None

    def __post_init__(self) -> None:
        if self.kind not in PUSH_FAULTS:
            raise ValueError(f"unknown push fault {self.kind!r}")


@dataclass
class GhPagesRemote:
    """A ``gh-pages`` branch: commits, and a ref that only moves forward.

    A tree is a flat ``{path: blob}`` mapping.  A commit names its parent, and
    a push succeeds only if that parent is still the head: the compare-and-swap
    git calls a fast-forward.  There is no state where half a push landed.
    """

    faults: tuple[PushFault, ...] = ()
    exists: bool = True
    head: int = 0
    trees: list[dict[str, str]] = field(default_factory=lambda: [{}])
    parents: list[int | None] = field(default_factory=lambda: [None])

    def tree(self, commit: int | None) -> dict[str, str]:
        return {} if commit is None else dict(self.trees[commit])

    @property
    def site(self) -> dict[str, str]:
        """What GitHub Pages serves now."""
        return self.tree(self.head if self.exists else None)

    def commit(self, parent: int | None, tree: Mapping[str, str]) -> int:
        """A commit in a clone: not on the branch until it is pushed."""
        self.trees.append(dict(tree))
        self.parents.append(parent)
        return len(self.trees) - 1

    def push(self, commit: int) -> bool:
        """Move the branch to ``commit`` if that is a fast-forward."""
        expected = self.head if self.exists else None
        if self.parents[commit] != expected:
            return False
        self.head, self.exists = commit, True
        return True

    def write(self, files: Mapping[str, str]) -> int:
        """Some other writer adds ``files`` on top of the current head."""
        base = self.head if self.exists else None
        commit = self.commit(base, {**self.tree(base), **files})
        self.push(commit)
        return commit

    def faults_for(self, run_id: str, attempt: int, push: int) -> frozenset[str]:
        """The faults that strike push number ``push`` (0: the clone)."""
        return frozenset(
            fault.kind
            for fault in self.faults
            if fault.run_id in (None, run_id)
            and fault.attempt in (None, attempt)
            and (push == 0 or fault.push in (None, push))
        )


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
