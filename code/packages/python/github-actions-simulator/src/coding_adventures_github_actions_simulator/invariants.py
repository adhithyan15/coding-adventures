"""The ten promises a deploy should keep, judged from a trace.

====  ============================================================
I1    only output that was built, and checked if the workflow has a check
      step, is published
I2    publishing is all or nothing
I3    an older commit never overwrites a newer one
I4    a job that holds write access runs only the publisher: no other
      checkout, script or action
I5    a failure the publisher did not recover from never ends green; a
      re-run publishes only after proving its commit is main's tip, and a
      re-run never ends green on main with the site still unpublished
I6    every job's time is bounded by a chosen limit
I7    only ``main`` is ever published
I8    one app cannot delay or cancel another app's deploy
I9    a queued, dropped or failed run shows as not successful, without
      waiting for the 35-day limit
I10   a deploy never loses another deploy's files (no lost update)
====  ============================================================
"""

from __future__ import annotations

from .model import DEFAULT_TIMEOUT
from .simulator import MAIN, Event, Trace

INVARIANTS = tuple(f"I{number}" for number in range(1, 11))


def violations(trace: Trace) -> dict[str, list[str]]:
    """Every broken promise, keyed by invariant.  Empty lists mean none seen."""
    found: dict[str, list[str]] = {name: [] for name in INVARIANTS}
    newest: dict[str, int] = {}
    for item in trace.publications:
        content = item.content
        run = trace.runs[item.run_id]
        label = f"{item.run_id} published {content.sha}"
        has_check = any(
            step.checks_dist for job in run.request.workflow.jobs for step in job.steps
        )
        if not (
            content.built
            and (content.checked or not has_check)
            and content.run_id == item.run_id
            and content.sha == run.request.sha
        ):
            found["I1"].append(f"{label} without a successful build and check")
        if content.partial:
            found["I2"].append(f"{label} from a build that did not finish")
        if content.seq < newest.get(item.destination, content.seq):
            found["I3"].append(f"{label} over a newer commit")
        newest[item.destination] = max(content.seq, newest.get(item.destination, 0))
        if content.ref != MAIN:
            found["I7"].append(f"{label} from {content.ref}")
    for event in trace.of_kind("publish_failed"):
        if any(
            (p.run_id, p.attempt) == (event.run_id, event.attempt)
            and (p.job, p.step) != (event.job, event.step)
            for p in trace.publications
        ):
            found["I2"].append(f"{event.run_id} published part of its site and failed")
    found["I5"] += _rerun_violations(trace)
    found["I10"] += _lost_updates(trace)
    for run_id, run in trace.runs.items():
        workflow = run.request.workflow
        for job in workflow.jobs:
            if job.runs_other_code and workflow.holds_any_write(job):
                found["I4"].append(
                    f"{run_id}: `{job.id}` runs other code with write access"
                )
            if job.timeout is None:
                found["I6"].append(f"{run_id}: `{job.id}` has no timeout-minutes")
        if run.conclusion == "pending":
            found["I9"].append(f"{run_id} never concluded")
    for event in trace.of_kind("run_expired"):
        found["I9"].append(
            f"{event.run_id} never concluded until the 35-day limit ended it"
        )
    for event in trace.of_kind("wrote"):
        job = trace.runs[event.run_id].request.workflow.job(event.job)
        if job.runs_other_code:
            found["I4"].append(f"{event.run_id}: `{event.job}` wrote to the repository")
    for event in trace.of_kind("job_end"):
        job = trace.runs[event.run_id].request.workflow.job(event.job)
        # The 5-minute grace for `always()` steps is part of the bound.
        if float(event.detail) > (job.timeout or DEFAULT_TIMEOUT) + 5:
            found["I6"].append(f"{event.run_id}: `{event.job}` outlived its bound")
    green = {
        (e.run_id, e.attempt) for e in trace.of_kind("run_end") if e.detail == "success"
    }
    for event in trace.events:
        if event.kind == "fault" and (event.run_id, event.attempt) in green:
            found["I5"].append(f"{event.run_id} ended green despite: {event.detail}")
        if event.kind == "blocked_by_other":
            minutes = _blocked_for(trace, event)
            found["I8"].append(
                f"{event.run_id} waited behind {event.detail} for {minutes:g} minutes"
            )
        if event.kind == "dropped_by_other":
            found["I8"].append(f"{event.run_id} was cancelled by {event.detail}")
        lost = event.kind in ("dropped", "refused", "rejected")
        if lost and trace.runs[event.run_id].conclusion == "success":
            found["I9"].append(f"{event.run_id} was {event.kind} but shows success")
    return {name: list(dict.fromkeys(items)) for name, items in found.items()}


def _rerun_violations(trace: Trace) -> list[str]:
    """What a second or later attempt must not do."""
    found = []
    proven = {
        (e.run_id, e.attempt, e.job)
        for e in trace.of_kind("rerun_check")
        if e.detail == "current"
    }
    for item in trace.publications:
        if item.attempt > 1 and (item.run_id, item.attempt, item.job) not in proven:
            found.append(
                f"{item.run_id}: a re-run published without proving main's tip"
            )
    # A green re-run must have the site out: published now or by an earlier
    # attempt.  A branch dispatch is rightly refused, so only main counts.
    done = [
        (e.run_id, e.attempt)
        for e in trace.of_kind("publish_end")
        if e.detail in ("published", "up-to-date")
    ]
    done += [(p.run_id, p.attempt) for p in trace.publications]
    for event in trace.of_kind("run_end"):
        request = trace.runs[event.run_id].request
        deploys = any(
            step.kind == "publish"
            for job in request.workflow.jobs
            for step in job.steps
        )
        if (
            deploys
            and request.ref == MAIN
            and event.attempt > 1
            and event.detail == "success"
            and not any(r == event.run_id and a <= event.attempt for r, a in done)
        ):
            found.append(f"{event.run_id}: a re-run ended green, unpublished")
    return found


def _lost_updates(trace: Trace) -> list[str]:
    """The newest publication to each destination must still be on the branch."""
    latest = {item.destination: item for item in trace.publications}
    return [
        f"{item.run_id} published {destination}/{name} and it is gone"
        for destination, item in latest.items()
        for name, blob in item.content.files
        if trace.site.get(f"{destination}/{name}") != blob
    ]


def _blocked_for(trace: Trace, blocked: Event) -> float:
    """Minutes from starting to wait until getting going, or giving up."""
    later = trace.events[trace.events.index(blocked) + 1 :]
    end = next(
        (
            e.time
            for e in later
            if (e.run_id, e.attempt) == (blocked.run_id, blocked.attempt)
            and e.kind in ("job_start", "job_cancelled", "run_end", "dropped")
            and (not blocked.job or e.job == blocked.job)
        ),
        None,
    )
    return float("inf") if end is None else end - blocked.time


def verdicts(trace: Trace) -> dict[str, str]:
    """``violated``, ``unresolved`` or ``held`` for each invariant.

    A violation is real even in a partly understood workflow.  The absence of
    one is only worth something when everything was understood.
    """
    other = "unresolved" if trace.unresolved else "held"
    return {
        name: "violated" if items else other
        for name, items in violations(trace).items()
    }
