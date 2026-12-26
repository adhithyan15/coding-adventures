"""The nine promises a deploy should keep, judged from a trace.

====  ============================================================
I1    only built and checked output is published
I2    publishing is all or nothing
I3    an older commit never overwrites a newer one
I4    a job that runs repository code never holds write access
I5    an injected failure never ends green; a re-run never publishes, and
      never ends green without publishing
I6    every job's time is bounded by a chosen limit
I7    only ``main`` is ever published
I8    another app cannot delay a deploy past 30 minutes, or cancel it
I9    a queued, dropped or failed run shows as not successful, without
      waiting for the 35-day limit
====  ============================================================
"""

from __future__ import annotations

from .model import DEFAULT_TIMEOUT
from .simulator import MAIN, Event, Trace

INVARIANTS = tuple(f"I{number}" for number in range(1, 10))
# A healthy publish takes about a minute, so waiting this long behind another
# app means that app is stuck or slow.
BLOCK_TOLERANCE = 30.0


def violations(trace: Trace) -> dict[str, list[str]]:
    """Every broken promise, keyed by invariant.  Empty lists mean none seen."""
    found: dict[str, list[str]] = {name: [] for name in INVARIANTS}
    newest: dict[str, int] = {}
    published = set()
    for item in trace.publications:
        content = item.content
        run = trace.runs[item.run_id]
        label = f"{item.run_id} published {content.sha}"
        published.add((item.run_id, item.attempt))
        if not (
            content.built
            and content.checked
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
    moved = {(p.run_id, p.attempt, p.time) for p in trace.publications}
    for event in trace.of_kind("publish_failed"):
        lost_reply = (event.run_id, event.attempt, event.time) in moved
        if (event.run_id, event.attempt) in published and not lost_reply:
            found["I2"].append(f"{event.run_id} published part of its site and failed")
    for run_id, run in trace.runs.items():
        workflow = run.request.workflow
        for job in workflow.jobs:
            if job.runs_repository_code and workflow.holds_any_write(job):
                found["I4"].append(f"{run_id}: `{job.id}` runs code with write access")
            if job.timeout is None:
                found["I6"].append(f"{run_id}: `{job.id}` has no timeout-minutes")
        if run.conclusion == "pending":
            found["I9"].append(f"{run_id} never concluded")
    for event in trace.of_kind("run_expired"):
        found["I9"].append(
            f"{event.run_id} never concluded until the 35-day limit ended it"
        )
    for event in trace.of_kind("run_end"):
        deploys = any(
            step.kind == "publish"
            for job in trace.runs[event.run_id].request.workflow.jobs
            for step in job.steps
        )
        if (
            deploys
            and event.attempt > 1
            and event.detail == "success"
            and (event.run_id, event.attempt) not in published
        ):
            found["I5"].append(f"{event.run_id}: a re-run ended green, unpublished")
    for run_id, attempt in sorted(published):
        if attempt > 1:
            found["I5"].append(f"{run_id}: a re-run published")
    for event in trace.of_kind("wrote"):
        job = trace.runs[event.run_id].request.workflow.job(event.job)
        if job.runs_repository_code:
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
            if minutes > BLOCK_TOLERANCE:
                found["I8"].append(
                    f"{event.run_id} waited behind {event.detail} "
                    f"for {minutes:g} minutes"
                )
        if event.kind == "dropped_by_other":
            found["I8"].append(f"{event.run_id} was cancelled by {event.detail}")
        lost = event.kind in ("dropped", "refused", "rejected")
        if lost and trace.runs[event.run_id].conclusion == "success":
            found["I9"].append(f"{event.run_id} was {event.kind} but shows success")
    return {name: list(dict.fromkeys(items)) for name, items in found.items()}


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
