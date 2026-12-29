"""The fault catalogue: every way a deploy can go wrong, as data.

A :class:`Fault` says which fakes to misconfigure and which story to tell
(one push, two racing pushes, a re-run ...).  :func:`simulate` builds fresh
fakes, tells the story and returns the trace.
"""

from __future__ import annotations

from dataclasses import dataclass, replace

from .fakes import (
    CANCEL_RUN,
    FAILURE,
    HANG,
    QUEUE_LIMIT,
    RUNNER_LOST,
    ArtifactStore,
    ConcurrencyController,
    GhPagesRemote,
    PushFault,
    Rule,
    RunnerPool,
    ScriptedExecutor,
    StepResult,
    VirtualClock,
)
from .model import Workflow
from .simulator import RunRequest, Simulator, Trace

EIGHT_DAYS = 8 * 24 * 60.0  # past the seven days the artifact is kept
FEATURE = "refs/heads/feature"
OUTSIDER = "someone-else"


@dataclass(frozen=True)
class Fault:
    name: str
    cwe: str
    story: str = "single"
    rules: tuple[Rule, ...] = ()
    pushes: tuple[PushFault, ...] = ()
    lost: frozenset[str] = frozenset()
    taken: frozenset[str] = frozenset()
    starved: frozenset[str] = frozenset()  # jobs never given a runner
    recovers: bool = False  # the publisher gets over it: the run ends green
    publications: int = 0  # how often the branch moves to our commit


def _rule(label: str, status: str = FAILURE, **extra) -> tuple[Rule, ...]:
    return (Rule(StepResult(status=status, **extra), label=label),)


def _old(*kinds: str) -> tuple[PushFault, ...]:
    """Server faults on every push of run ``old``'s first attempt."""
    return tuple(PushFault(kind, run_id="old", attempt=1) for kind in kinds)


# Slow, yet inside the deploy workflows' 30-minute build limit.
_SLOW_OLD = (Rule(StepResult(minutes=20), label="build", run_id="old"),)

CATALOGUE: tuple[Fault, ...] = (
    Fault("no-fault", "-", recovers=True, publications=1),
    Fault("npm-registry-down", "CWE-703", rules=_rule("install")),
    Fault("npm-lock-drift", "CWE-703", rules=_rule("install")),
    Fault("build-fails", "CWE-754", rules=_rule("build")),
    Fault("check-dist-fails", "CWE-754", rules=_rule("check-dist")),
    Fault("upload-fails", "CWE-754", rules=_rule("upload")),
    Fault("build-hangs", "CWE-400", rules=_rule("build", HANG)),
    Fault("publish-hangs", "CWE-400", rules=_rule("publish", HANG)),
    Fault("runner-lost-in-build", "CWE-703", rules=_rule("build", RUNNER_LOST)),
    Fault("runner-lost-in-publish", "CWE-703", rules=_rule("publish", RUNNER_LOST)),
    Fault("cancelled-in-build", "CWE-703", rules=_rule("build", CANCEL_RUN)),
    Fault("cancelled-in-publish", "CWE-703", rules=_rule("publish", CANCEL_RUN)),
    Fault("artifact-missing", "CWE-754", lost=frozenset({"*"})),
    Fault(
        "artifact-empty",
        "CWE-754",
        rules=(Rule(StepResult(empty_output=True), label="build"),),
    ),
    Fault("artifact-name-taken", "CWE-754", taken=frozenset({"*"})),
    Fault("clone-fails", "CWE-703", pushes=(PushFault("clone_failure"),)),
    Fault("push-403", "CWE-703", pushes=(PushFault("forbidden"),)),
    Fault(
        "network-before-first-push",
        "CWE-703",
        pushes=(PushFault("network_before", push=1),),
        recovers=True,
        publications=1,
    ),
    Fault("network-down-for-every-push", "CWE-703", pushes=_old("network_before")),
    Fault(
        "reply-lost-after-push",
        "CWE-703",
        pushes=(PushFault("network_after", push=1),),
        recovers=True,
        publications=1,
    ),
    Fault(
        "reply-lost-and-fetch-fails",
        "CWE-703",
        pushes=(
            PushFault("network_after", push=1),
            PushFault("fetch_failure", push=1),
        ),
        recovers=True,
        publications=1,
    ),
    # Fail closed: published, but the run cannot know it, so it is red.
    Fault(
        "reply-lost-then-another-writer",
        "CWE-367",
        pushes=(
            PushFault("network_after", push=1),
            PushFault("writer_after_push", push=1),
        ),
        publications=1,
    ),
    Fault(
        "concurrent-write-elsewhere",
        "CWE-367",
        pushes=(PushFault("competing_writer", push=1),),
        recovers=True,
        publications=1,
    ),
    Fault(
        "concurrent-write-elsewhere-every-time",
        "CWE-367",
        pushes=(PushFault("competing_writer"),),
    ),
    Fault(
        "concurrent-write-same-destination",
        "CWE-367",
        pushes=(PushFault("competing_same", push=1),),
    ),
    Fault(
        "build-writes-repository",
        "CWE-250",
        rules=(Rule(StepResult(wants_write=True), label="build"),),
    ),
    Fault("dispatch-from-branch", "CWE-284", story="dispatch-branch"),
    Fault("older-run-finishes-last", "CWE-362", story="race", rules=_SLOW_OLD),
    Fault("three-pushes-while-busy", "CWE-362", story="burst", rules=_SLOW_OLD),
    Fault(
        "rerun-old-after-new",
        "CWE-362",
        story="rerun-old",
        pushes=_old("forbidden"),
    ),
    Fault(
        "rerun-after-expiry",
        "CWE-754",
        story="rerun-late",
        pushes=_old("forbidden"),
    ),
    Fault(
        "another-app-is-slow",
        "CWE-400",
        story="other-app",
        rules=(Rule(StepResult(status=HANG), label="build", run_id="other"),),
    ),
    Fault("group-held-forever", "CWE-400", story="held"),
    Fault("platform-fails-run-without-jobs", "CWE-703", story="refused"),
    # Documented: runs past 100 pending are refused.
    Fault("queue-full", "CWE-400", story="overflow"),
    Fault(
        "runner-never-assigned",
        "CWE-400",
        story="starved",
        starved=frozenset({"old/build"}),
    ),
    Fault(
        "deploy-runner-never-assigned",
        "CWE-400",
        story="starved",
        starved=frozenset({"old/deploy"}),
    ),
    # Re-runs while main still points at the commit: allowed to publish.
    Fault(
        "rerun-failed-after-failed-publish",
        "CWE-754",
        story="rerun-failed",
        pushes=_old("forbidden"),
    ),
    Fault(
        "rerun-all-after-failed-publish",
        "CWE-754",
        story="rerun-all",
        pushes=_old("forbidden"),
    ),
    Fault(
        "rerun-failed-after-failed-build",
        "CWE-754",
        story="rerun-failed",
        rules=(Rule(StepResult(status=FAILURE), label="build", attempt=1),),
    ),
    Fault(
        "rerun-all-after-failed-build",
        "CWE-754",
        story="rerun-all",
        rules=(Rule(StepResult(status=FAILURE), label="build", attempt=1),),
    ),
    # Re-runs after main moved: the deploy job must refuse.
    Fault(
        "stale-rerun-failed",
        "CWE-362",
        story="stale-rerun-failed",
        pushes=_old("forbidden"),
    ),
    Fault(
        "stale-rerun-all",
        "CWE-362",
        story="stale-rerun-all",
        pushes=_old("forbidden"),
    ),
    Fault(
        "rerun-cannot-reach-main",
        "CWE-703",
        story="rerun-failed",
        pushes=_old("forbidden"),
        rules=_rule("rerun-check"),
    ),
)


def fault(name: str) -> Fault:
    return next(item for item in CATALOGUE if item.name == name)


def every_step_fails(workflow: Workflow) -> tuple[Fault, ...]:
    """One fault per step, so no step is left untried."""
    return tuple(
        Fault(
            f"{job.id}[{step.index}]-{status}",
            "CWE-754",
            rules=(Rule(StepResult(status=status), job=job.id, index=step.index),),
        )
        for job in workflow.jobs
        for step in job.steps
        for status in (FAILURE, HANG, RUNNER_LOST, CANCEL_RUN)
    )


def simulate(
    workflow: Workflow,
    item: Fault,
    newest_first: bool = False,
    rerun_skipped: bool = False,
    rerun_replaces: bool = False,
) -> Trace:
    """Tell ``item``'s story about ``workflow`` with fresh fakes."""
    refuse = frozenset({"old"}) if item.story == "refused" else frozenset()
    groups = ConcurrencyController(newest_first=newest_first, refuse=refuse)
    simulator = Simulator(
        ScriptedExecutor(item.rules),
        VirtualClock(),
        ArtifactStore(lost=item.lost, taken=item.taken, rerun_replaces=rerun_replaces),
        GhPagesRemote(faults=item.pushes),
        groups,
        RunnerPool(starved=item.starved),
        rerun_skipped,
    )
    old = RunRequest("old", workflow, sha="c1", seq=1)
    new = RunRequest("new", workflow, sha="c2", seq=2, at=2)
    # The group the workflow queues in: on the file, or on the publishing job.
    settings = [workflow.concurrency] + [
        job.concurrency
        for job in workflow.jobs
        if any(step.kind == "publish" for step in job.steps)
    ]
    group = next((c.group.lower() for c in settings if c), "")
    story = item.story
    if story == "dispatch-branch":
        simulator.submit(replace(old, event="workflow_dispatch", ref=FEATURE))
    elif story == "race":
        simulator.submit(old)
        simulator.submit(new)
    elif story == "burst":
        simulator.submit(old)
        simulator.submit(new)
        simulator.submit(replace(new, run_id="newest", sha="c3", seq=3, at=3))
    elif story == "rerun-old":
        simulator.submit(old)
        simulator.submit(replace(new, at=60))
        simulator.rerun_failed("old", at=120)
    elif story.endswith(("rerun-failed", "rerun-all")):
        simulator.submit(old)
        if story.startswith("stale"):  # a commit that starts no run of this app
            simulator.push_main("c2", 2, at=30)
        again = simulator.rerun_all if "all" in story else simulator.rerun_failed
        again("old", at=60)
    elif story == "rerun-late":
        simulator.submit(old)
        simulator.rerun_failed("old", at=EIGHT_DAYS)
    elif story == "other-app":
        neighbour = replace(workflow, name=f"neighbour of {workflow.name}")
        if (
            workflow.concurrency
            and workflow.concurrency.group.lower() != "gh-pages-deployment"
        ):
            # A per-app group: the neighbour has its own.
            neighbour = replace(
                neighbour, concurrency=replace(workflow.concurrency, group="neighbour")
            )
        simulator.submit(replace(old, run_id="other", workflow=neighbour))
        simulator.submit(new)
    elif story == "held":
        if group:
            groups.running[group] = OUTSIDER
        simulator.submit(old)
    elif story == "overflow":
        if group:
            groups.running[group] = OUTSIDER
        for number in range(QUEUE_LIMIT + 1):
            simulator.submit(replace(old, run_id=f"run{number}", seq=number))
    else:
        simulator.submit(old)
    return simulator.run()
