"""Compare restart-first and snapshot-round actor scheduling by exact counts."""

from __future__ import annotations

import argparse
import hashlib
import json
from collections import deque
from dataclasses import dataclass
from enum import Enum
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
REPORT_DIR = ROOT / "specs" / "data" / "papers" / "experiments" / "actor-1973"


@dataclass(frozen=True)
class ActorSpec:
    """One actor's finite response script; each entry is one message turn."""

    identifier: str
    sends: tuple[tuple[str, ...], ...]
    stop_after: int | None = None

    def __post_init__(self) -> None:
        if not self.identifier:
            raise ValueError("actor identifier must not be empty")
        if self.stop_after is not None and not 1 <= self.stop_after <= len(self.sends):
            raise ValueError("stop_after must identify a scripted turn")


@dataclass(frozen=True)
class Spawn:
    """Create a new actor after a sender's numbered receive turn."""

    sender: str
    turn: int
    actor: ActorSpec


@dataclass(frozen=True)
class Workload:
    identifier: str
    actors: tuple[ActorSpec, ...]
    delivery_limit: int = 100_000
    spawns: tuple[Spawn, ...] = ()

    def __post_init__(self) -> None:
        if not self.identifier or self.delivery_limit < 0:
            raise ValueError("workload needs an identifier and nonnegative limit")
        names = [actor.identifier for actor in self.actors]
        if not names or len(names) != len(set(names)):
            raise ValueError("workload needs unique actors")
        future = {spawn.actor.identifier for spawn in self.spawns}
        if future & set(names) or len(future) != len(self.spawns):
            raise ValueError("spawned actors need unique, new identities")
        initial_names = set(names)
        actors = {actor.identifier: actor for actor in self.actors}
        actors.update({spawn.actor.identifier: spawn.actor for spawn in self.spawns})
        for spawn in self.spawns:
            if spawn.sender not in actors or not 1 <= spawn.turn <= len(actors[spawn.sender].sends):
                raise ValueError("spawn needs an existing scripted sender turn")
        for actor in actors.values():
            for targets in actor.sends:
                if any(target not in initial_names and target != actor.identifier for target in targets):
                    raise ValueError(
                        "send targets must exist initially or be the sending actor itself"
                    )


class Policy(Enum):
    RESTART_FIRST = "restart-first"
    SNAPSHOT_ROUND = "snapshot-round"


@dataclass(frozen=True)
class Result:
    policy: str
    event_log: tuple[dict[str, object], ...]
    order: tuple[str, ...]
    deliveries: int
    rounds: int
    copied_entries: int
    eligibility_probes: int
    first_rank: dict[str, int]
    max_intervening_while_ready: dict[str, int]
    final_mailboxes: tuple[tuple[str, ...], ...]
    final_state: tuple[tuple[str, int], ...]


@dataclass(frozen=True)
class _Message:
    identifier: str
    sender: str
    target: str


class _Actor:
    def __init__(self, spec: ActorSpec) -> None:
        self.spec = spec
        self.turn = 0
        self.stopped = False
        self.mailbox: deque[_Message] = deque()


class ScriptExhaustedError(RuntimeError):
    """A runnable message reached an actor with no scripted response left."""


def validate_trace(
    event_log: tuple[dict[str, object], ...],
    initial_actor_ids: tuple[str, ...],
    actor_ids: tuple[str, ...],
    pending: tuple[tuple[str, ...], ...],
) -> None:
    """Check message identity, send-before-receive causality, and FIFO order."""
    if (
        len(actor_ids) != len(pending)
        or len(set(actor_ids)) != len(actor_ids)
        or not set(initial_actor_ids) <= set(actor_ids)
        or len(set(initial_actor_ids)) != len(initial_actor_ids)
    ):
        raise ValueError("pending mailboxes need one unique actor identity each")
    sent: dict[str, tuple[str, str, int]] = {}
    send_order: dict[str, list[str]] = {}
    receive_order: dict[str, list[str]] = {}
    received: set[str] = set()
    created = set(initial_actor_ids)
    delivered_actors: set[str] = set()
    for index, event in enumerate(event_log):
        kind = event.get("kind")
        if kind == "spawn":
            parent = str(event["sender"])
            child = str(event["target"])
            if parent not in created or parent not in delivered_actors or child not in actor_ids or child in created:
                raise ValueError("spawn must create a new tracked child from a live actor")
            created.add(child)
        elif kind == "send":
            message = str(event["message"])
            target = str(event["target"])
            if message in sent:
                raise ValueError(f"duplicate send for {message}")
            sender = str(event["sender"])
            if target not in created:
                raise ValueError(f"message targets an actor not yet created: {target}")
            if sender == "input":
                if target not in initial_actor_ids:
                    raise ValueError("initial input cannot send to a later-created actor")
            elif sender.startswith("create:"):
                parent = sender.removeprefix("create:")
                if parent not in delivered_actors:
                    raise ValueError("created actor's initial message has no creator turn")
            elif sender not in delivered_actors:
                raise ValueError(f"message sender has no prior actor turn: {sender}")
            sent[message] = (target, sender, index)
            send_order.setdefault(target, []).append(message)
        elif kind == "receive":
            message = str(event["message"])
            target = str(event["target"])
            if message in received:
                raise ValueError(f"duplicate receive for {message}")
            if message not in sent:
                raise ValueError(f"receive before send for {message}")
            sent_target, sent_sender, sent_index = sent[message]
            if sent_target != target or sent_sender != str(event["sender"]) or sent_index >= index:
                raise ValueError(f"invalid send/receive causality for {message}")
            if target not in created:
                raise ValueError(f"message delivered to an actor not yet created: {target}")
            received.add(message)
            delivered_actors.add(target)
            receive_order.setdefault(target, []).append(message)
    pending_by_target = dict(zip(actor_ids, pending))
    for target in actor_ids:
        sent_to_target = send_order.get(target, [])
        received_for_target = receive_order.get(target, [])
        queued_for_target = list(pending_by_target[target])
        if sent_to_target[: len(received_for_target)] != received_for_target:
            raise ValueError(f"mailbox order is not FIFO for {target}")
        if sent_to_target[len(received_for_target) :] != queued_for_target:
            raise ValueError(f"pending messages are not the FIFO suffix for {target}")
    if set(sent) != received | {message for mailbox in pending for message in mailbox}:
        raise ValueError("sent messages must be received once or remain queued once")


def run(workload: Workload, policy: Policy) -> Result:
    """Run a scripted workload and retain the full deterministic event trace."""
    actors = {spec.identifier: _Actor(spec) for spec in workload.actors}
    order = [spec.identifier for spec in workload.actors]
    events: list[dict[str, object]] = []
    ready_since: dict[str, int] = {}
    message_number = 0
    delivery_count = 0

    def send(sender: str, target: str) -> None:
        nonlocal message_number
        message_number += 1
        message = _Message(f"m{message_number:06d}", sender, target)
        was_empty = not actors[target].mailbox
        actors[target].mailbox.append(message)
        if was_empty and not actors[target].stopped:
            ready_since[target] = delivery_count
        events.append(
            {"kind": "send", "message": message.identifier, "sender": sender, "target": target}
        )

    # Initial input mail is represented explicitly so conservation includes it.
    for spec in workload.actors:
        if spec.sends:
            send("input", spec.identifier)

    rounds = 0
    copied_entries = 0
    eligibility_probes = 0
    first_rank: dict[str, int] = {}
    max_intervening: dict[str, int] = {}
    spawns_by_turn: dict[tuple[str, int], list[Spawn]] = {}
    for spawn in workload.spawns:
        spawns_by_turn.setdefault((spawn.sender, spawn.turn), []).append(spawn)

    def process(name: str) -> None:
        nonlocal delivery_count
        actor = actors[name]
        if actor.turn >= len(actor.spec.sends):
            raise ScriptExhaustedError(f"actor script exhausted with runnable mail: {name}")
        message = actor.mailbox.popleft()
        actor.turn += 1
        delivery_count += 1
        first_rank.setdefault(name, delivery_count)
        if name in ready_since:
            max_intervening[name] = max(
                max_intervening.get(name, 0), delivery_count - 1 - ready_since[name]
            )
        events.append(
            {
                "kind": "receive",
                "message": message.identifier,
                "sender": message.sender,
                "target": name,
                "turn": actor.turn,
            }
        )
        if not actor.mailbox:
            ready_since.pop(name, None)

        actions = actor.spec.sends[actor.turn - 1]
        for target in actions:
            send(name, target)
        for spawn in spawns_by_turn.get((name, actor.turn), ()):
            child = _Actor(spawn.actor)
            actors[spawn.actor.identifier] = child
            order.append(spawn.actor.identifier)
            events.append(
                {"kind": "spawn", "sender": name, "target": spawn.actor.identifier, "turn": actor.turn}
            )
            if spawn.actor.sends:
                send(f"create:{name}", spawn.actor.identifier)
        if actor.spec.stop_after == actor.turn:
            actor.stopped = True
            ready_since.pop(name, None)
            events.append({"kind": "stop", "actor": name, "turn": actor.turn})

    while True:
        rounds += 1
        snapshot = tuple(order)
        copied_entries += len(snapshot)
        if policy is Policy.RESTART_FIRST:
            eligible = None
            for name in snapshot:
                eligibility_probes += 1
                if actors[name].mailbox and not actors[name].stopped:
                    eligible = name
                    break
            if eligible is None:
                break
            if delivery_count >= workload.delivery_limit:
                raise RuntimeError("delivery limit reached with runnable mail")
            process(eligible)
            continue

        did_work = False
        for name in snapshot:
            eligibility_probes += 1
            actor = actors[name]
            if actor.mailbox and not actor.stopped:
                if delivery_count >= workload.delivery_limit:
                    raise RuntimeError("delivery limit reached with runnable mail")
                process(name)
                did_work = True
        if not did_work:
            break

    final_mailboxes = tuple(
        tuple(message.identifier for message in actors[name].mailbox) for name in order
    )
    final_state = tuple((name, actors[name].turn) for name in order)
    validate_trace(tuple(events), tuple(spec.identifier for spec in workload.actors), tuple(order), final_mailboxes)
    return Result(
        policy.value,
        tuple(events),
        tuple(event["target"] for event in events if event["kind"] == "receive"),
        delivery_count,
        rounds,
        copied_entries,
        eligibility_probes,
        first_rank,
        max_intervening,
        final_mailboxes,
        final_state,
    )


def build_workloads() -> tuple[Workload, ...]:
    """Build the fixed insertion-order, active-count, and all-ready matrix."""
    workloads = []
    for count in (2, 16, 128):
        idle = tuple(f"I{i:03d}" for i in range(count - 2))
        orders = (
            ("ab", ("A", "B") + idle),
            ("ba", ("B", "A") + idle),
            ("idle-prefix", idle + ("A", "B")),
            ("tail-only", ("A",) + idle + ("B",)),
        )
        for h in (1, 2, 8, 64):
            for label, order in orders:
                actors = []
                for name in order:
                    if name == "A":
                        sends = tuple(("A",) if turn < h else () for turn in range(1, h + 1))
                    elif name == "B":
                        sends = ((),)
                    else:
                        sends = ()
                    actors.append(ActorSpec(name, sends))
                workloads.append(Workload(f"{label}-n{count}-h{h}", tuple(actors)))

        all_ready = tuple(
            ActorSpec(f"R{i:03d}", ((),)) for i in range(count)
        )
        workloads.append(Workload(f"all-ready-n{count}", all_ready))
    return tuple(workloads)


def render_report() -> str:
    """Serialize only deterministic inputs, outcomes, and operation counts."""
    cases = []
    matrix = build_workloads()
    report_ids = {"ab-n2-h8", "ba-n2-h8", "tail-only-n128-h8", "all-ready-n128"}
    for workload in matrix:
        for policy in Policy:
            result = run(workload, policy)
            if workload.identifier not in report_ids:
                continue
            cases.append(
                {
                    "workload": workload.identifier,
                    "policy": result.policy,
                    "actor_count": len(workload.actors),
                    "active_actor_count": sum(bool(actor.sends) for actor in workload.actors),
                    "scripted_turns": {
                        actor.identifier: len(actor.sends)
                        for actor in workload.actors
                        if actor.identifier in {"A", "B"} and actor.sends
                    },
                    "delivery_limit": workload.delivery_limit,
                    "order_prefix": list(result.order[:10]),
                    "deliveries": result.deliveries,
                    "rounds_including_final_empty_scan": result.rounds,
                    "actor_entries_copied": result.copied_entries,
                    "eligibility_probes": result.eligibility_probes,
                    "b_first_dispatch_rank": result.first_rank.get("B"),
                    "b_max_intervening_deliveries_while_ready": result.max_intervening_while_ready.get("B"),
                }
            )
    return json.dumps(
        {
            "format": "actor-scheduling-experiment/v1",
            "measurement_boundary": "deterministic model operation counts; no wall-clock timings",
            "matrix_cases_run": len(matrix),
            "policy_runs_evaluated": len(matrix) * len(Policy),
            "reported_cases": len(cases),
            "reported_workloads": sorted(report_ids),
            "policies": [policy.value for policy in Policy],
            "cases": cases,
        },
        indent=2,
        sort_keys=True,
    ) + "\n"


def write_report() -> tuple[Path, Path, str]:
    data = render_report().encode("utf-8")
    digest = hashlib.sha256(data).hexdigest()
    snapshot = REPORT_DIR / "snapshots" / "sha256" / digest
    REPORT_DIR.mkdir(parents=True, exist_ok=True)
    snapshot.parent.mkdir(parents=True, exist_ok=True)
    report = REPORT_DIR / "report.json"
    report.write_bytes(data)
    snapshot.write_bytes(data)
    return report, snapshot, digest


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--write", action="store_true", help="write report and content-addressed copy")
    args = parser.parse_args()
    if args.write:
        report, snapshot, digest = write_report()
        print(f"report={report.relative_to(ROOT)}")
        print(f"snapshot={snapshot.relative_to(ROOT)}")
        print(f"sha256={digest}")
    else:
        print(render_report(), end="")


if __name__ == "__main__":
    main()
