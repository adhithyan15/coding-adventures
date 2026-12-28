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
    JOB_TIMEOUT,
    MAX_RERUNS,
    RERUN_WINDOW_MINUTES,
    RUN_LIMIT_MINUTES,
    RUNNER_LOST,
    SUCCESS,
    ArtifactStore,
    ConcurrencyController,
    Content,
    GhPagesRemote,
    MainBranch,
    RunnerPool,
    ScriptedExecutor,
    StepCall,
    VirtualClock,
)
from .model import DEFAULT_TIMEOUT, Concurrency, Job, Step, Workflow
from .publisher import INLINE, SCRIPT, Outcome, publish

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
    started: bool = False  # past the workflow-level group
    submitted: float = 0.0


@dataclass(frozen=True)
class Publication:
    content: Content
    destination: str
    run_id: str
    attempt: int
    time: float
    job: str = ""
    step: int = -1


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
    site: dict[str, str] = field(default_factory=dict)  # gh-pages afterwards

    def of_kind(self, kind: str) -> list[Event]:
        return [event for event in self.events if event.kind == kind]


def path_matches(pattern: str, path: str) -> bool:
    """GitHub path filters: ``**`` crosses ``/``; ``*`` and ``?`` do not.

    No regular expression and no backtracking: we keep the *set* of places in
    the pattern that the path read so far could have reached, so the work is at
    most ``len(path) * len(pattern)`` (CWE-1333).
    """
    if len(pattern) > 500:
        raise Unresolved("path pattern is too long")
    tokens = re.findall(r"\*\*|\*|\?|[^*?]", pattern, re.DOTALL)
    end = len(tokens)

    def closure(places: set[int]) -> set[int]:
        # A star may match nothing, so the place after it is reachable too.
        for place in list(places):
            while place < end and tokens[place] in ("*", "**"):
                place += 1
                places.add(place)
        return places

    places = closure({0})
    for character in path:
        following: set[int] = set()
        for place in places:
            if place == end:
                continue
            token = tokens[place]
            if token == "**" or (token == "*" and character != "/"):
                following.add(place)
            elif token == character or (token == "?" and character != "/"):
                following.add(place + 1)
        places = closure(following)
    return end in places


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


# A job yields how many minutes to sleep, or None to sleep until woken.
JobCoroutine = Generator[float | None, str | None, None]


class Simulator:
    """Run requests against fakes.  Every collaborator is a parameter."""

    def __init__(
        self,
        executor: ScriptedExecutor,
        clock: VirtualClock,
        artifacts: ArtifactStore,
        remote: GhPagesRemote,
        concurrency: ConcurrencyController,
        runners: RunnerPool | None = None,
        rerun_skipped: bool = False,
        main: MainBranch | None = None,
    ) -> None:
        self.executor = executor
        self.clock = clock
        self.artifacts = artifacts
        self.remote = remote
        self.concurrency = concurrency
        self.runners = runners or RunnerPool()
        self.main = main or MainBranch()
        # Undocumented: does "re-run failed jobs" re-evaluate a skipped job
        # that depends on nothing that failed?
        self.rerun_skipped = rerun_skipped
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

    def push_main(self, sha: str, seq: int, at: float) -> None:
        """A commit lands on ``main`` that starts no run of these workflows."""
        self._at(max(at, self.clock.now), lambda: self.main.advance(sha, seq))

    def rerun_failed(self, run_id: str, at: float) -> None:
        """ "Re-run failed jobs": same run, commit, ref and artifacts."""
        self._at(max(at, self.clock.now), lambda: self._rerun(run_id, False))

    def rerun_all(self, run_id: str, at: float) -> None:
        """ "Re-run all jobs": every job again, at the same commit and ref."""
        self._at(max(at, self.clock.now), lambda: self._rerun(run_id, True))

    def run(self, until: float = float("inf")) -> Trace:
        """Process events up to ``until``; a snapshot leaves runs pending."""
        while self._queue and self._queue[0][0] <= until:
            moment, _, action = heapq.heappop(self._queue)
            self.clock.advance_to(moment)
            action()
        self.trace.site = self.remote.site
        return self.trace

    # ── runs ────────────────────────────────────────────────────────────

    def _arrive(self, request: RunRequest) -> None:
        for note in request.workflow.unresolved:
            self._unresolved(note)
        if request.run_id in self.trace.runs:
            raise ValueError(f"run id {request.run_id!r} was already used")
        if request.ref == MAIN:  # the event tells us where main is
            self.main.advance(request.sha, request.seq)
        if not triggers(request.workflow, request):
            return
        run = Run(request, submitted=self.clock.now)
        self.trace.runs[request.run_id] = run
        self._limit(run)
        self._enter(run)

    def _rerun(self, run_id: str, everything: bool) -> None:
        run = self.trace.runs.get(run_id)
        if run is None or run.conclusion == "pending":
            return
        if not everything and run.conclusion == "success":
            return
        too_late = self.clock.now - run.submitted > RERUN_WINDOW_MINUTES
        if too_late or run.attempt > MAX_RERUNS:
            self._log("rerun_refused", run, detail="30 days or 50 re-runs")
            return
        # Failed (and, we assume, cancelled) jobs and all that depend on them.
        again = {
            j
            for j, result in run.jobs.items()
            if everything or result in ("failure", "cancelled")
        }
        for job in run.request.workflow.jobs:
            if again & set(job.needs):
                again.add(job.id)
        if not everything and "cancelled" in run.jobs.values():
            self._unresolved("whether 're-run failed jobs' includes cancelled jobs")
        unclear = {
            j
            for j, result in run.jobs.items()
            if result == "skipped" and j not in again
        }
        if unclear:
            self._unresolved(
                "whether 're-run failed jobs' re-evaluates an unrelated skipped job"
            )
            if self.rerun_skipped:
                again |= unclear
        run.jobs = {j: r for j, r in run.jobs.items() if j not in again}
        run.attempt += 1
        run.conclusion, run.cancelled, run.interrupted = "pending", False, set()
        run.started = False
        self._limit(run)
        self._enter(run)

    def _limit(self, run: Run) -> None:
        """GitHub cancels a run after 35 days, waiting included."""
        attempt = run.attempt

        def expire() -> None:
            if run.conclusion == "pending" and run.attempt == attempt:
                self._log("run_expired", run, detail="35-day run limit")
                self._cancel(run)

        self._at(self.clock.now + RUN_LIMIT_MINUTES, expire)

    def _group_name(self, run: Run, setting: Concurrency) -> str:
        return re.sub(
            r"\$\{\{\s*github\.ref\s*\}\}", lambda _: run.request.ref, setting.group
        ).lower()

    def _note_wait(self, run: Run, group: str, job: str = "") -> None:
        member = self.concurrency.running.get(group, "")
        if "/" in member and any(
            f"{e.run_id}/{e.job}" == member
            for e in self.trace.of_kind("waiting_for_runner")
        ):
            self._unresolved(
                "whether a job waiting for a runner holds its concurrency group"
            )
        holder = self.trace.runs.get(member.split("/")[0])
        name = holder.request.workflow.name if holder else "an unknown workflow"
        own = name == run.request.workflow.name
        self._log("waiting" if own else "blocked_by_other", run, job, detail=name)

    def _drop(self, member: str, by: Run) -> None:
        """A newer pending member replaced ``member``."""
        run_id, _, job_id = member.partition("/")
        victim = self.trace.runs[run_id]
        self._log("dropped", victim, job_id, detail="replaced by a newer pending one")
        if victim.request.workflow.name != by.request.workflow.name:
            self._log(
                "dropped_by_other", victim, job_id, detail=by.request.workflow.name
            )
        if job_id:
            self._wake_job((run_id, job_id), "dropped")
        else:
            victim.conclusion = "cancelled"

    def _wake_job(self, key: tuple[str, str], signal: str) -> None:
        entry = self._live.get(key)
        if entry:
            entry[1] += 1
            self._at(self.clock.now, self._waker(key, entry[1], signal))

    def _release(self, group: str, member: str) -> None:
        """Leave ``group`` and let the next member, run or job, go."""
        following = self.concurrency.finish(group, member)
        run_id, _, job_id = following.partition("/")
        if job_id:
            self._wake_job((run_id, job_id), "go")
        elif run_id in self.trace.runs:
            self.trace.runs[run_id].started = True
            self._schedule(self.trace.runs[run_id])

    def _enter(self, run: Run) -> None:
        """Pass through the concurrency group, if there is one."""
        setting = run.request.workflow.concurrency
        run_id = run.request.run_id
        if run_id in self.concurrency.refuse:
            self._log("refused", run, detail="failed by the platform with no jobs")
            run.conclusion = "failure"
            return
        if setting is None:
            run.started = True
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
            run.conclusion = self.concurrency.rejected_conclusion
            return
        if decision == "wait":
            self._note_wait(run, run.group)
        for member in dropped:
            self._drop(member, run)
        if interrupt in self.trace.runs:
            self._cancel(self.trace.runs[interrupt])
        if decision == "start":
            run.started = True
            self._schedule(run)

    def _cancel(self, run: Run, except_job: str = "") -> None:
        run.cancelled = True
        run.interrupted |= {j for r, j in self._live if r == run.request.run_id}
        self._log("run_cancelled", run)
        for run_id, job_id in list(self._live):
            if run_id == run.request.run_id and job_id != except_job:
                self._wake_job((run_id, job_id), "cancel")
        if not run.started:  # still pending in its group: no job ever starts
            run.conclusion = "cancelled"
            self._log("run_end", run, detail=run.conclusion)
            self._release(run.group, run.request.run_id)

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
            entry[0] = self._job_lifecycle(run, job)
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
            return evaluate(
                condition.node,
                run.request.ref,
                status,
                run.attempt,
                run.request.event,
            )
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
            self._release(run.group, run.request.run_id)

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
        if minutes is not None:
            self._at(self.clock.now + minutes, self._waker(key, entry[1], None))

    def _job_lifecycle(self, run: Run, job: Job) -> JobCoroutine:
        """Group, then runner, then steps.  Only the steps are timed."""
        member = f"{run.request.run_id}/{job.id}"
        setting = job.concurrency
        group = self._group_name(run, setting) if setting else ""
        signal = None
        if setting:
            decision, dropped, _ = self.concurrency.submit(
                group, member, False, setting.queue_max
            )
            for other in dropped:
                self._drop(other, run)
            if decision == "reject":
                self._log("rejected", run, job.id, detail="concurrency queue is full")
                signal = "dropped"
            elif decision == "wait":
                self._note_wait(run, group, job.id)
                signal = yield None
        if signal not in ("cancel", "dropped"):
            delay = self.runners.wait(run.request.run_id, job.id)
            if delay != 0.0:
                self._log("waiting_for_runner", run, job.id)
                signal = yield delay
        if signal in ("cancel", "dropped"):
            run.jobs[job.id] = "cancelled"
            self._log("job_cancelled", run, job.id, detail="never started")
        else:
            self._log("job_start", run, job.id)
            yield from self._job(run, job)
        if setting:
            # A job-level group is held until the job ends.
            self._release(group, member)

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
        # An `always()` step after a job timeout gets GitHub's 5-minute grace.
        remaining = 5.0 if state.timed_out else max(deadline - self.clock.now, 0.0)
        limit = min(remaining, step.timeout or remaining)
        minutes = float("inf") if answer.status == HANG else answer.minutes
        if answer.status == JOB_TIMEOUT:
            minutes, limit = float("inf"), remaining
        # The publisher clones first; its own running time passes after that.
        publishing, refused = None, ""
        if step.kind == "publish":
            publishing, refused = self._start_publish(run, job, step, state)
        signal = yield min(minutes, limit)
        published: Outcome | None = None
        spent = minutes
        # Each push, and each wait between pushes, is time in which other runs
        # act and in which this step can still be cancelled or time out.
        undisturbed = answer.status == SUCCESS and minutes <= limit
        while publishing and undisturbed and signal != "cancel":
            try:
                wait = next(publishing) / 60.0
            except StopIteration as stop:
                published = stop.value
                break
            if spent + wait > limit:
                signal = yield max(limit - spent, 0.0)
                minutes = float("inf")
                break
            signal = yield wait
            spent += wait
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
        elif step.always_fails:
            outcome, why = FAILURE, "the script exits non-zero"
        elif step.fails_on_rerun and run.attempt != 1:
            outcome, why = FAILURE, "the script refuses a re-run"
        elif answer.wants_write and not run.request.workflow.can_write(job):
            outcome, why = FAILURE, "403: the job token is read-only"
        else:
            if answer.wants_write:
                self._log("wrote", run, job.id, step.index)
            if step.kind == "publish":
                why = refused
                if published is not None and published.status == "failed":
                    why = published.why
            else:
                why = self._effect(run, job, step, state, answer.empty_output)
            outcome = FAILURE if why else SUCCESS
        if publishing:
            status = published.status if published else "interrupted"
            self._log("publish_end", run, job.id, step.index, status)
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
        # A fixed name, which a deploy replaces, and a hashed one, which it
        # only adds.  An unfinished build is missing the second.
        files = [("index.html", request.sha)]
        if not partial:
            files.append((f"assets/app-{request.sha}.js", request.sha))
        return Content(
            request.sha,
            request.seq,
            request.ref,
            request.run_id,
            built,
            False,
            partial,
            tuple(files),
        )

    def _effect(
        self, run: Run, job: Job, step: Step, state: _JobState, empty: bool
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
        if step.checks_out_publisher:
            state.has_publisher = True
        if step.rerun_check:
            return self._rerun_check(run, job, step, state)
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
        return ""

    def _rerun_check(self, run: Run, job: Job, step: Step, state: _JobState) -> str:
        """``git ls-remote`` main, and fail unless it is this run's commit."""
        if "REMOTE_URL" not in dict(step.env) and not state.has_publisher:
            return "there is no checkout, so no `origin` to ask"
        stale = self.main.sha != run.request.sha
        self._log(
            "rerun_check", run, job.id, step.index, "stale" if stale else "current"
        )
        return "main has moved on; refusing a stale re-run" if stale else ""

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
        name = step.input("name", "artifact")
        why = self.artifacts.upload(
            run.request.run_id,
            name,
            state.dist,
            self.clock.now,
            days,
            step.input("overwrite") == "true",
            run.attempt,
        )
        earlier = self.artifacts.attempts.get((run.request.run_id, name), run.attempt)
        if why and earlier < run.attempt:
            self._unresolved(
                "whether a re-run may upload a name an earlier attempt used"
            )
        return why

    def _start_publish(self, run: Run, job: Job, step: Step, state: _JobState):
        """Return the publisher coroutine, cloned, or why it cannot start."""
        spec = step.publisher
        if spec.variant == "script" and not state.has_publisher:
            return None, "the publisher script is not checked out"
        content = state.directories.get(spec.publish_dir)
        if content is None and spec.publish_dir.rstrip("/").endswith("dist"):
            content = state.dist
        if content is None:
            return None, "publish_dir does not exist"

        def landed(_commit: int) -> None:
            self.trace.publications.append(
                Publication(
                    content,
                    spec.destination,
                    run.request.run_id,
                    run.attempt,
                    self.clock.now,
                    job.id,
                    step.index,
                )
            )

        publishing = publish(
            self.remote,
            spec.destination,
            content.files,
            run.request.run_id,
            run.attempt,
            INLINE if spec.variant == "inline" else SCRIPT,
            run.request.workflow.can_write(job),
            landed,
        )
        self._log("publish_start", run, job.id, step.index, spec.destination)
        next(publishing)  # the clone
        return publishing, ""


@dataclass
class _JobState:
    """What one job's runner remembers between steps."""

    failed: bool = False
    timed_out: bool = False
    dist: Content | None = None
    has_publisher: bool = False  # code/scripts is in the workspace
    directories: dict[str, Content] = field(default_factory=dict)
