"""Synthetic HOS03 guest policies used by the shared profile fixtures.

These examples deliberately hold policy outside the generic event machine:
one models a FIFO batch monitor and the other a protected message scheduler.
"""

from __future__ import annotations

import math

from .core import MAX_SAFE_TICK, Effect, JsonValue, Stimulus, Transition


def _string(data: dict[str, JsonValue], key: str) -> str:
    value = data.get(key)
    return value if type(value) is str else ""


def _positive_integer(data: dict[str, JsonValue], key: str) -> int | None:
    value = data.get(key)
    if type(value) is str:
        text = value.strip()
        if not text:
            return None
        try:
            parsed = float(text)
        except ValueError:
            return None
        if (
            math.isfinite(parsed)
            and parsed.is_integer()
            and 0 < parsed <= MAX_SAFE_TICK
        ):
            return int(parsed)
        return None
    if type(value) is int and 0 < value <= MAX_SAFE_TICK:
        return value
    if (
        type(value) is float
        and math.isfinite(value)
        and value.is_integer()
        and 0 < value <= MAX_SAFE_TICK
    ):
        return int(value)
    return None


def _effect(kind: str, **data: JsonValue) -> Effect:
    return Effect(kind, data)


class BatchMonitorProfile:
    """Synthetic FIFO job monitor; one service unit is consumed per tick."""

    profile_id = "synthetic-batch-monitor-v1"

    def initial_state(self) -> JsonValue:
        return {"queued": [], "active": None, "completed": []}

    def transition(self, state: JsonValue, tick: int, stimulus: Stimulus) -> Transition:
        if type(state) is not dict:
            raise ValueError("batch state must be a record")
        queued = state["queued"]
        completed = state["completed"]
        active = state["active"]
        if type(queued) is not list or type(completed) is not list:
            raise ValueError("batch queues must be lists")
        next_state = {"queued": queued, "active": active, "completed": completed}
        effects: list[Effect] = []
        if stimulus.kind == "job.submit":
            job_id = _string(stimulus.data, "id")
            service = _positive_integer(stimulus.data, "serviceTicks")
            duplicate = any(job.get("id") == job_id for job in queued)
            duplicate = duplicate or (active is not None and active.get("id") == job_id)
            duplicate = duplicate or job_id in completed
            if not job_id or service is None or duplicate:
                effects.append(
                    _effect("job.rejected", id=job_id, reason="invalid-or-duplicate")
                )
            else:
                queued.append({"id": job_id, "remaining": service})
                effects.append(
                    _effect("job.accepted", id=job_id, queuePosition=str(len(queued)))
                )
        elif stimulus.kind == "clock.tick":
            if active is None and queued:
                active = queued.pop(0)
                next_state["active"] = active
                effects.append(_effect("job.started", id=active["id"]))
            if active is not None:
                active["remaining"] -= 1
                effects.append(
                    _effect(
                        "job.serviced",
                        id=active["id"],
                        remaining=str(active["remaining"]),
                    )
                )
                if active["remaining"] == 0:
                    job_id = active["id"]
                    completed.append(job_id)
                    next_state["active"] = None
                    effects.append(_effect("job.completed", id=job_id))
        else:
            effects.append(
                Effect(
                    "stimulus.ignored",
                    {"kind": stimulus.kind, "reason": "unsupported-by-profile"},
                )
            )
        _ = tick
        return Transition(next_state, effects)


class ProtectedMessageSchedulerProfile:
    """Synthetic round-robin scheduler with recipient capability checks."""

    profile_id = "synthetic-protected-message-scheduler-v1"

    def initial_state(self) -> JsonValue:
        return {"tasks": [], "cursor": 0, "messages": []}

    def transition(self, state: JsonValue, tick: int, stimulus: Stimulus) -> Transition:
        if type(state) is not dict:
            raise ValueError("scheduler state must be a record")
        tasks = state["tasks"]
        messages = state["messages"]
        if type(tasks) is not list or type(messages) is not list:
            raise ValueError("scheduler queues must be lists")
        next_state = {"tasks": tasks, "cursor": state["cursor"], "messages": messages}
        effects: list[Effect] = []
        if stimulus.kind == "task.create":
            task_id = _string(stimulus.data, "id")
            quantum = _positive_integer(stimulus.data, "quantum")
            duplicate = any(task.get("id") == task_id for task in tasks)
            if not task_id or quantum is None or duplicate:
                effects.append(
                    _effect("task.rejected", id=task_id, reason="invalid-or-duplicate")
                )
            else:
                tasks.append(
                    {
                        "id": task_id,
                        "quantum": quantum,
                        "remaining": quantum,
                        "capability": f"cap:{task_id}",
                    }
                )
                effects.append(
                    _effect("task.created", id=task_id, quantum=str(quantum))
                )
        elif stimulus.kind == "message.send":
            recipient = _string(stimulus.data, "to")
            task = next(
                (candidate for candidate in tasks if candidate["id"] == recipient),
                None,
            )
            if task is None or stimulus.data.get("capability") != task["capability"]:
                effects.append(
                    _effect(
                        "ipc.denied",
                        to=recipient,
                        reason="capability-check-failed",
                    )
                )
            else:
                body = stimulus.data.get("body", "")
                messages.append({"to": recipient, "body": body})
                effects.append(_effect("ipc.enqueued", to=recipient, body=body))
        elif stimulus.kind == "clock.tick":
            if tasks:
                cursor = next_state["cursor"] % len(tasks)
                next_state["cursor"] = cursor
                task = tasks[cursor]
                effects.append(
                    _effect(
                        "scheduler.dispatched",
                        id=task["id"],
                        quantumRemaining=str(task["remaining"]),
                    )
                )
                index = next(
                    (
                        i
                        for i, message in enumerate(messages)
                        if message["to"] == task["id"]
                    ),
                    None,
                )
                if index is not None:
                    message = messages.pop(index)
                    effects.append(
                        _effect("ipc.delivered", to=task["id"], body=message["body"])
                    )
                task["remaining"] -= 1
                if task["remaining"] == 0:
                    effects.append(_effect("scheduler.preempted", id=task["id"]))
                    task["remaining"] = task["quantum"]
                    next_state["cursor"] = (cursor + 1) % len(tasks)
        else:
            effects.append(
                Effect(
                    "stimulus.ignored",
                    {"kind": stimulus.kind, "reason": "unsupported-by-profile"},
                )
            )
        _ = tick
        return Transition(next_state, effects)


__all__ = ["BatchMonitorProfile", "ProtectedMessageSchedulerProfile"]
