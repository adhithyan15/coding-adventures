"""The discrete-event engine: GitHub's scheduling, on a virtual clock.

Several runs can be in flight at once, which is what makes races visible::

    time ->   0        1                 6              31
    run A     build .......................... (slow) ... publish (old!)
    run B              build ..... publish (new)

Every job is a Python generator that *yields the minutes its next step will
take*.  The engine keeps a priority queue of wake-up times, resumes whichever
job is due first and moves the clock there.  Cancelling a job is resuming it
early with the word ``cancel``.  Nothing sleeps and nothing is concurrent, so
the same inputs always give the same trace.
"""

from __future__ import annotations

import heapq
import re
from collections.abc import Callable, Generator
from dataclasses import dataclass, field, replace

from .errors import Unresolved
from .expressions import evaluate
from .fakes import (
    CANCEL_RUN,
    FAILURE,
    HANG,
    RUNNER_LOST,
    SUCCESS,
    ArtifactStore,
    ConcurrencyController,
    Content,
    GhPagesRemote,
    ScriptedExecutor,
    StepCall,
    VirtualClock,
)
from .model import DEFAULT_TIMEOUT, Job, Step, Workflow

MAIN = "refs/heads/main"


@dataclass(frozen=True)
class RunRequest:
    """One event arriving at GitHub."""

    run_id: str
    workflow: Workflow
    event: str = "push"
    ref: str = MAIN
    sha: str = "c1"
    seq: int = 1
    at: float = 0.0
    changed: tuple[str, ...] | None = None  # None: assume the path filter matches


@dataclass
class Run:
    request: RunRequest
    attempt: int = 1
    conclusion: str = "pending"
    jobs: dict[str, str] = field(default_factory=dict)
    cancelled: bool = False
    interrupted: set[str] = field(default_factory=set)  # jobs cut off
    group: str = ""


@dataclass(frozen=True)
class Publication:
    content: Content
    destination: str
    run_id: str
    attempt: int
    time: float


@dataclass(frozen=True)
class Event:
    kind: str
    run_id: str
    attempt: int = 1
    job: str = ""
    step: int = -1
    detail: str = ""
    time: float = 0.0


@dataclass
class Trace:
    """Everything that happened.  Invariants are judged from this alone."""

    runs: dict[str, Run] = field(default_factory=dict)
    publications: list[Publication] = field(default_factory=list)
    events: list[Event] = field(default_factory=list)
    unresolved: list[str] = field(default_factory=list)

    def of_kind(self, kind: str) -> list[Event]:
        return [event for event in self.events if event.kind == kind]


def path_matches(pattern: str, path: str) -> bool:
    """GitHub path filters: ``**`` crosses ``/``; ``*`` and ``?`` do not."""
    if pattern.count("*") > 8 or len(pattern) > 500:  # bound backtracking
        raise Unresolved("path pattern is too complex")
    regex = ""
    for piece in re.split(r"(\*\*|\*|\?)", pattern):
        regex += {"**": ".*", "*": "[^/]*", "?": "[^/]"}.get(piece, re.escape(piece))
    return re.fullmatch(regex, path) is not None


def triggers(workflow: Workflow, request: RunRequest) -> bool:
    """Would this event start a run at all?"""
    on = workflow.triggers
    if request.event == "workflow_dispatch":
        # A dispatch runs on whatever ref the person picks.
        return on.dispatch
    if request.event != "push" or not on.push:
        return False
    branch = request.ref.removeprefix("refs/heads/")
    if on.branches and not any(path_matches(p, branch) for p in on.branches):
        return False
    if on.paths and request.changed is not None:
        return any(path_matches(p, f) for p in on.paths for f in request.changed)
    return True


JobCoroutine = Generator[float, str, None]


class Simulator:
    """Run requests against fakes.  Every collaborator is a parameter."""

    def __init__(
        self,
        executor: ScriptedExecutor,
        clock: VirtualClock,
        artifacts: ArtifactStore,
        remote: GhPagesRemote,
        concurrency: ConcurrencyController,
    ) -> None:
        self.executor = executor
        self.clock = clock
        self.artifacts = artifacts
        self.remote = remote
        self.concurrency = concurrency
        self.trace = Trace()
        self._queue: list[tuple[float, int, Callable[[], None]]] = []
        self._order = 0
        # (run_id, job_id) -> [generator, token]; the token voids stale wake-ups.
        self._live: dict[tuple[str, str], list] = {}

    # ── plumbing ────────────────────────────────────────────────────────

    def _at(self, moment: float, action: Callable[[], None]) -> None:
        self._order += 1
        heapq.heappush(self._queue, (moment, self._order, action))

    def _log(
        self, kind: str, run: Run, job: str = "", step: int = -1, detail: str = ""
    ) -> None:
        self.trace.events.append(
            Event(
                kind,
                run.request.run_id,
                run.attempt,
                job,
                step,
                detail,
                self.clock.now,
            )
        )

    def _unresolved(self, note: str) -> None:
        if note not in self.trace.unresolved:
            self.trace.unresolved.append(note)

    def submit(self, request: RunRequest) -> None:
        self._at(max(request.at, self.clock.now), lambda: self._arrive(request))

    def rerun_failed(self, run_id: str, at: float) -> None:
        """ "Re-run failed jobs": same run, commit, ref and artifacts."""
        self._at(max(at, self.clock.now), lambda: self._rerun(run_id))

    def run(self) -> Trace:
        while self._queue:
            moment, _, action = heapq.heappop(self._queue)
            self.clock.advance_to(moment)
            action()
        return self.trace

    # ── runs ────────────────────────────────────────────────────────────

    def _arrive(self, request: RunRequest) -> None:
        for note in request.workflow.unresolved:
            self._unresolved(note)
        if request.run_id in self.trace.runs:
            raise ValueError(f"run id {request.run_id!r} was already used")
        if not triggers(request.workflow, request):
            return
        run = Run(request)
        self.trace.runs[request.run_id] = run
        self._enter(run)

    def _rerun(self, run_id: str) -> None:
        run = self.trace.runs.get(run_id)
        if run is None or run.conclusion in ("pending", "success"):
            return
        # Keep successful jobs; rerun the rest and everything downstream.
        again = {j for j, result in run.jobs.items() if result != "success"}
        for job in run.request.workflow.jobs:
            if again & set(job.needs):
                again.add(job.id)
        run.jobs = {j: r for j, r in run.jobs.items() if j not in again}
        run.attempt += 1
        run.conclusion, run.cancelled, run.interrupted = "pending", False, set()
        self._enter(run)

    def _enter(self, run: Run) -> None:
        """Pass through the concurrency group, if there is one."""
        setting = run.request.workflow.concurrency
        run_id = run.request.run_id
        if run_id in self.concurrency.refuse:
            self._log("refused", run, detail="failed by the platform with no jobs")
            run.conclusion = "failure"
            return
        if setting is None:
            self._schedule(run)
            return
        run.group = re.sub(
            r"\$\{\{\s*github\.ref\s*\}\}", lambda _: run.request.ref, setting.group
        ).lower()
        decision, dropped, interrupt = self.concurrency.submit(
            run.group,
            run_id,
            setting.cancel_in_progress,
            setting.queue_max,
        )
        if decision == "reject":
            self._log("rejected", run, detail="concurrency queue is full")
            self._unresolved("how a run rejected by a full queue concludes")
            run.conclusion = self.concurrency.rejected_conclusion
            return
        if decision == "wait":
            holder = self.trace.runs.get(self.concurrency.running.get(run.group, ""))
            name = holder.request.workflow.name if holder else "an unknown workflow"
            kind = "waiting"
            if name != run.request.workflow.name:
                kind = "blocked_by_other"
            self._log(kind, run, detail=name)
        for other in dropped:
            victim = self.trace.runs[other]
            self._log("dropped", victim, detail="replaced by a newer pending run")
            victim.conclusion = "cancelled"
        if interrupt in self.trace.runs:
            self._cancel(self.trace.runs[interrupt])
        if decision == "start":
            self._schedule(run)

    def _cancel(self, run: Run, except_job: str = "") -> None:
        run.cancelled = True
        run.interrupted |= {j for r, j in self._live if r == run.request.run_id}
        self._log("run_cancelled", run)
        for (run_id, job_id), entry in list(self._live.items()):
            if run_id == run.request.run_id and job_id != except_job:
                entry[1] += 1
                self._at(
                    self.clock.now, self._waker((run_id, job_id), entry[1], "cancel")
                )

    def _schedule(self, run: Run) -> None:
        """Start every job whose needs are settled; conclude when all are."""
        workflow = run.request.workflow
        for job in workflow.jobs:
            key = (run.request.run_id, job.id)
            if job.id in run.jobs or key in self._live:
                continue
            if not set(job.needs) <= set(run.jobs):
                continue
            if not self._job_should_run(run, job):
                run.jobs[job.id] = "skipped"
                self._log("job_skipped", run, job.id)
                continue
            entry = [None, 0]
            self._live[key] = entry
            entry[0] = self._job(run, job)
            self._log("job_start", run, job.id)
            self._advance(key, None)
        if run.conclusion == "pending" and len(run.jobs) == len(workflow.jobs):
            self._conclude(run)

    def _job_should_run(self, run: Run, job: Job) -> bool:
        ancestors = [run.jobs[a] for a in run.request.workflow.ancestors(job.id)]

        def status(name: str) -> bool:
            if name == "always":
                return True
            if name == "cancelled":
                return run.cancelled
            if run.cancelled:
                return False
            if name == "success":
                return all(result == "success" for result in ancestors)
            return "failure" in ancestors

        return self._condition(run, job.condition, status)

    def _condition(self, run: Run, condition, status) -> bool:
        if condition is None:
            return status("success")
        if condition.node is None:
            self._unresolved(condition.problem)
            return False
        try:
            return evaluate(condition.node, run.request.ref, status)
        except Unresolved as problem:
            self._unresolved(str(problem))
            return False

    def _conclude(self, run: Run) -> None:
        workflow = run.request.workflow
        if run.cancelled:
            run.conclusion = "cancelled"
        elif any(
            run.jobs[j.id] == "failure" and not j.continue_on_error
            for j in workflow.jobs
        ):
            run.conclusion = "failure"
        elif any(result == "cancelled" for result in run.jobs.values()):
            run.conclusion = "cancelled"
        else:
            run.conclusion = "success"
        self._log("run_end", run, detail=run.conclusion)
        if run.group:
            following = self.concurrency.finish(run.group, run.request.run_id)
            if following in self.trace.runs:
                self._schedule(self.trace.runs[following])

    # ── jobs and steps ──────────────────────────────────────────────────

    def _waker(self, key: tuple[str, str], token: int, signal: str | None):
        def wake() -> None:
            entry = self._live.get(key)
            if entry and entry[1] == token:
                self._advance(key, signal)

        return wake

    def _advance(self, key: tuple[str, str], signal: str | None) -> None:
        entry = self._live[key]
        try:
            minutes = entry[0].send(signal)
        except StopIteration:
            del self._live[key]
            self._schedule(self.trace.runs[key[0]])
            return
        entry[1] += 1
        self._at(self.clock.now + minutes, self._waker(key, entry[1], None))

    def _job(self, run: Run, job: Job) -> JobCoroutine:
        deadline = self.clock.now + (job.timeout or DEFAULT_TIMEOUT)
        started = self.clock.now
        state = _JobState()
        if run.cancelled:
            self._unresolved("steps of a job started after the run was cancelled")
        for step in job.steps:

            def status(name: str) -> bool:
                stopped = job.id in run.interrupted or state.timed_out
                if name == "always":
                    return True
                if name == "cancelled":
                    return stopped
                if stopped:
                    return False
                return state.failed == (name == "failure")

            if not self._condition(run, step.condition, status):
                self._log("step_skipped", run, job.id, step.index)
                continue
            lost = yield from self._step(run, job, step, state, deadline)
            if lost:
                break
        if job.id in run.interrupted or state.timed_out:
            result = "cancelled"
        else:
            result = "failure" if state.failed else "success"
        run.jobs[job.id] = result
        self._log("job_end", run, job.id, detail=f"{self.clock.now - started:g}")

    def _step(self, run: Run, job: Job, step: Step, state: _JobState, deadline: float):
        """Run one step.  Returns True if the runner was lost."""
        request = run.request
        answer = self.executor.execute(
            StepCall(
                request.run_id,
                run.attempt,
                job.id,
                step.index,
                step.name,
                step.labels,
            )
        )
        # peaceiris clones the branch first and pushes at the end.
        base = self.remote.clone() if step.kind == "publish" else 0
        # An `always()` step after a job timeout gets GitHub's 5-minute grace.
        remaining = 5.0 if state.timed_out else max(deadline - self.clock.now, 0.0)
        limit = min(remaining, step.timeout or remaining)
        minutes = float("inf") if answer.status == HANG else answer.minutes
        signal = yield min(minutes, limit)
        outcome, why = SUCCESS, ""
        if signal == "cancel":
            outcome, why = "cancelled", "the run was cancelled"
        elif minutes > limit:
            outcome, why = FAILURE, "step timeout"
            if limit == remaining:
                outcome, why = "cancelled", "job timeout"
                state.timed_out = True
        elif answer.status == CANCEL_RUN:
            self._cancel(run, except_job=job.id)
            outcome, why = "cancelled", "the run was cancelled"
        elif answer.status == RUNNER_LOST:
            outcome, why = FAILURE, "runner lost"
        elif answer.status == FAILURE:
            outcome, why = FAILURE, "injected failure"
        elif answer.wants_write and not run.request.workflow.can_write(job):
            outcome, why = FAILURE, "403: the job token is read-only"
        else:
            if answer.wants_write:
                self._log("wrote", run, job.id, step.index)
            why = self._effect(run, step, state, answer.empty_output, base, job)
            outcome = FAILURE if why else SUCCESS
        if outcome != SUCCESS:
            if step.builds and state.dist is None:
                state.dist = self._content(request, built=False, partial=True)
            elif step.builds:
                state.dist = replace(state.dist, built=False, partial=True)
            self._log("fault", run, job.id, step.index, why)
            if step.kind == "publish":
                self._log("publish_failed", run, job.id, step.index, why)
            if outcome == FAILURE and not (
                step.continue_on_error and why != "runner lost"
            ):
                state.failed = True
        elif answer.empty_output:
            self._log("fault", run, job.id, step.index, "empty output")
        self._log("step_end", run, job.id, step.index, outcome)
        return why == "runner lost"

    @staticmethod
    def _content(request: RunRequest, built: bool, partial: bool) -> Content:
        return Content(
            request.sha, request.seq, request.ref, request.run_id, built, False, partial
        )

    def _effect(
        self, run: Run, step: Step, state: _JobState, empty: bool, base: int, job: Job
    ) -> str:
        """What a successful step does.  Returns why it failed, or ``""``."""
        request = run.request
        if step.builds:
            state.dist = None
            if not empty:
                state.dist = self._content(request, built=True, partial=False)
        if step.checks_dist:
            if state.dist is None:
                return "there is no built output to check"
            state.dist = replace(state.dist, checked=True)
        if step.kind == "upload":
            return self._upload(run, step, state)
        if step.kind == "download":
            name = step.input("name")
            if not name:
                self._unresolved("download-artifact without a `name`")
                return "download needs a name"
            content, why = self.artifacts.download(request.run_id, name, self.clock.now)
            if content is not None:
                state.directories[step.input("path", ".")] = content
            return why
        if step.kind == "publish":
            return self._publish(run, step, state, base, job)
        return ""

    def _upload(self, run: Run, step: Step, state: _JobState) -> str:
        if state.dist is None:
            if step.input("if-no-files-found", "warn") == "error":
                return "no files were found to upload"
            return ""
        try:
            days = float(step.input("retention-days", "90"))
        except ValueError:
            self._unresolved("retention-days is not a number")
            return "bad retention-days"
        return self.artifacts.upload(
            run.request.run_id,
            step.input("name", "artifact"),
            state.dist,
            self.clock.now,
            days,
            step.input("overwrite") == "true",
        )

    def _publish(
        self, run: Run, step: Step, state: _JobState, base: int, job: Job
    ) -> str:
        if not step.input("github_token"):
            self._unresolved("publishing without `github_token`")
            return "no token"
        if not run.request.workflow.can_write(job):
            return "403: the job token is read-only"
        directory = step.input("publish_dir", "public")
        content = state.directories.get(directory)
        if content is None and directory.rstrip("/").endswith("dist"):
            content = state.dist
        if content is None:
            return "publish_dir does not exist"
        destination = step.input("destination_dir", ".")
        moved, why = self.remote.push(
            base, {destination: content}, run.request.run_id, run.attempt
        )
        if moved:
            self.trace.publications.append(
                Publication(
                    content,
                    destination,
                    run.request.run_id,
                    run.attempt,
                    self.clock.now,
                )
            )
        return why


@dataclass
class _JobState:
    """What one job's runner remembers between steps."""

    failed: bool = False
    timed_out: bool = False
    dist: Content | None = None
    directories: dict[str, Content] = field(default_factory=dict)
