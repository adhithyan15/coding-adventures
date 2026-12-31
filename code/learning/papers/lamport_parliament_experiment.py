"""A deterministic synthetic model of shared prepare rounds and vote safety."""

from __future__ import annotations

import hashlib
import json
import sys
from itertools import product
from pathlib import Path

from mach_experiment_io import atomic_write_beneath, read_beneath

ACCEPTORS = ("A", "B", "C")
QUORUMS = ("AB", "BC", "CA", "AB")
RECOVERY_QUORUMS = ("AB", "AC", "BC")
SLOTS = (1, 2, 3, 4)
FORMAT = "lamport-part-time-parliament-experiment/v1"
REPORT_NAME = "report.json"
CODE_ROOT = Path(__file__).resolve().parents[2]
REPORT_DIR = (
    CODE_ROOT / "specs" / "data" / "papers" / "experiments" / "lamport-parliament-1998"
)
REPORT_PATH = REPORT_DIR / REPORT_NAME


def leader_change_masks() -> list[tuple[int, int, int]]:
    """Return all three-boundary change masks in deterministic lexicographic order."""
    return [tuple(bits) for bits in product((0, 1), repeat=3)]  # type: ignore[return-value]


def _mask(mask: object) -> tuple[int, int, int]:
    if not isinstance(mask, (tuple, list)) or len(mask) != 3:
        raise ValueError("a leader-change mask must contain three boundary bits")
    if any(type(bit) is not int or bit not in (0, 1) for bit in mask):
        raise ValueError("leader-change mask bits must be integer zero or one")
    return tuple(mask)  # type: ignore[return-value]


def _slot_epochs(mask: tuple[int, int, int]) -> tuple[int, int, int, int]:
    epoch = 0
    result = []
    for index in range(4):
        if index and mask[index - 1]:
            epoch += 1
        result.append(epoch)
    return tuple(result)  # type: ignore[return-value]


def _pair_for_epoch(epoch: int) -> str:
    return QUORUMS[epoch % len(QUORUMS)]


def _message(
    *,
    phase: str,
    direction: str,
    source: str,
    destination: str,
    acceptor: str,
    slots: list[int],
    ballot: int,
    round_id: str,
) -> dict[str, object]:
    return {
        "phase": phase,
        "direction": direction,
        "from": source,
        "to": destination,
        "acceptor": acceptor,
        "slots": list(slots),
        "ballot": ballot,
        "round_id": round_id,
    }


def _emit_round(
    messages: list[dict[str, object]],
    *,
    phase: str,
    epoch: int,
    slots: list[int],
    pair: str,
    round_id: str,
) -> None:
    """Append two requests and two replies, retaining sender/receiver identity."""
    proposer = f"P{epoch + 1}"
    ballot = epoch + 1
    voters = tuple(pair)
    for voter in voters:
        messages.append(
            _message(
                phase=phase,
                direction="request",
                source=proposer,
                destination=voter,
                acceptor=voter,
                slots=slots,
                ballot=ballot,
                round_id=round_id,
            )
        )
    for voter in voters:
        messages.append(
            _message(
                phase=phase,
                direction="reply",
                source=voter,
                destination=proposer,
                acceptor=voter,
                slots=slots,
                ballot=ballot,
                round_id=round_id,
            )
        )


def vote_oracle(votes: list[dict[str, object]]) -> list[tuple[int, int, str]]:
    """Find per-ballot choices from distinct persistent acceptor records only."""
    groups: dict[tuple[int, int, str], set[str]] = {}
    for vote in votes:
        if not isinstance(vote, dict):
            raise TypeError("each accepted vote must be an object")
        slot, ballot, value, voter = (
            vote.get("slot"),
            vote.get("ballot"),
            vote.get("value"),
            vote.get("voter"),
        )
        if type(slot) is not int or slot not in SLOTS:
            raise ValueError("accepted vote slot is outside the four-slot fixture")
        if type(ballot) is not int or ballot < 1:
            raise ValueError("accepted vote ballot must be a positive integer")
        if type(value) is not str or not value:
            raise ValueError("accepted vote value must be a nonempty string")
        if type(voter) is not str or voter not in ACCEPTORS:
            raise ValueError("accepted vote voter is not a fixture acceptor")
        groups.setdefault((slot, ballot, value), set()).add(voter)
    return sorted(key for key, voters in groups.items() if len(voters) >= 2)


def record_proposal(
    proposals: dict[tuple[int, int], str], slot: int, ballot: int, value: str
) -> str:
    """Enforce one value per slot and ballot before any acceptor vote is appended."""
    if type(slot) is not int or slot not in SLOTS:
        raise ValueError("proposal slot is outside the four-slot fixture")
    if type(ballot) is not int or ballot < 1:
        raise ValueError("proposal ballot must be a positive integer")
    if type(value) is not str or not value:
        raise ValueError("proposal value must be a nonempty string")
    key = (slot, ballot)
    previous = proposals.get(key)
    if previous is not None and previous != value:
        raise ValueError("a ballot cannot propose two values for one slot")
    proposals[key] = value
    return value


def _acceptance_rows(
    slot: int, ballot: int, pair: str, value: str
) -> list[dict[str, object]]:
    return [
        {"slot": slot, "ballot": ballot, "value": value, "voter": voter}
        for voter in pair
    ]


def _emit_prepare_round(
    messages: list[dict[str, object]],
    promises: dict[tuple[str, int], int],
    *,
    epoch: int,
    slots: list[int],
    pair: str,
    round_id: str,
) -> None:
    ballot = epoch + 1
    # Validate the whole quorum/slot batch before changing any promise or
    # emitting a success trace. A rejection cannot leave half a quorum updated.
    for voter in pair:
        for slot in slots:
            if ballot < promises.get((voter, slot), 0):
                raise ValueError("prepare ballot moved backwards for an acceptor slot")
    for voter in pair:
        for slot in slots:
            promises[(voter, slot)] = ballot
    _emit_round(
        messages,
        phase="prepare",
        epoch=epoch,
        slots=slots,
        pair=pair,
        round_id=round_id,
    )


def _emit_accept_round(
    messages: list[dict[str, object]],
    promises: dict[tuple[str, int], int],
    *,
    epoch: int,
    slot: int,
    pair: str,
    round_id: str,
) -> None:
    ballot = epoch + 1
    if any(promises.get((voter, slot), 0) != ballot for voter in pair):
        raise ValueError("accept round lacks a current prepare promise from its quorum")
    _emit_round(
        messages,
        phase="accept",
        epoch=epoch,
        slots=[slot],
        pair=pair,
        round_id=round_id,
    )


def simulate_policy(policy: str, change_mask: object) -> dict[str, object]:
    """Emit a sequential four-slot trace with monotonic per-slot promises."""
    mask = _mask(change_mask)
    if policy not in ("per-slot", "shared-prepare"):
        raise ValueError("policy must be per-slot or shared-prepare")
    epochs = _slot_epochs(mask)
    epoch_count = max(epochs) + 1
    messages: list[dict[str, object]] = []
    promises: dict[tuple[str, int], int] = {}
    proposals: dict[tuple[int, int], str] = {}
    accepted_votes: list[dict[str, object]] = []
    slot_ballots: dict[str, int] = {}
    epoch_starts = {
        index
        for index, epoch in enumerate(epochs)
        if index == 0 or epoch != epochs[index - 1]
    }

    for index, (slot, epoch) in enumerate(zip(SLOTS, epochs, strict=True)):
        pair = _pair_for_epoch(epoch)
        if policy == "per-slot" or index in epoch_starts:
            covered_slots = [slot] if policy == "per-slot" else list(SLOTS[index:])
            _emit_prepare_round(
                messages,
                promises,
                epoch=epoch,
                slots=covered_slots,
                pair=pair,
                round_id=(
                    f"prepare-slot-{slot}"
                    if policy == "per-slot"
                    else f"prepare-epoch-{epoch + 1}"
                ),
            )

        ballot = epoch + 1
        value = f"V{slot}"
        record_proposal(proposals, slot, ballot, value)
        _emit_accept_round(
            messages,
            promises,
            epoch=epoch,
            slot=slot,
            pair=pair,
            round_id=f"accept-slot-{slot}",
        )
        accepted_votes.extend(_acceptance_rows(slot, ballot, pair, value))
        slot_ballots[str(slot)] = ballot

    promise_touches = sum(
        len(message["slots"])
        for message in messages
        if message["phase"] == "prepare" and message["direction"] == "reply"
    )
    choices = vote_oracle(accepted_votes)
    return {
        "policy": policy,
        "mask": "".join(map(str, mask)),
        "epoch_count": epoch_count,
        "slot_epochs": {
            str(slot): epoch for slot, epoch in zip(SLOTS, epochs, strict=True)
        },
        "slot_ballots": slot_ballots,
        "messages": messages,
        "message_count": len(messages),
        "promise_touches": promise_touches,
        "accepted_votes": accepted_votes,
        "chosen_values": [list(choice) for choice in choices],
    }


def _highest_accepted(votes: list[dict[str, object]], voter: str, slot: int):
    candidates = [
        vote for vote in votes if vote["voter"] == voter and vote["slot"] == slot
    ]
    if not candidates:
        return None
    maximum = max(vote["ballot"] for vote in candidates)
    top = [vote for vote in candidates if vote["ballot"] == maximum]
    values = {vote["value"] for vote in top}
    if len(values) != 1:
        raise ValueError("one acceptor has conflicting values at the same ballot")
    vote = top[0]
    return {"slot": vote["slot"], "ballot": vote["ballot"], "value": vote["value"]}


def simulate_recovery(
    old_quorum: str, new_quorum: str, *, prefer_fresh: bool
) -> dict[str, object]:
    """Run a dropped-notice recovery with a correct or faulty proposer choice."""
    if old_quorum not in RECOVERY_QUORUMS or new_quorum not in RECOVERY_QUORUMS:
        raise ValueError("recovery quorum must be AB, AC, or BC")
    if old_quorum == new_quorum or len(set(old_quorum) & set(new_quorum)) != 1:
        raise ValueError("recovery requires two distinct intersecting quorum pairs")
    if type(prefer_fresh) is not bool:
        raise ValueError("prefer_fresh must be a boolean")
    new_voters = tuple(new_quorum)
    promises: dict[tuple[str, int], int] = {}
    votes: list[dict[str, object]] = []
    messages: list[dict[str, object]] = []

    # The old quorum really prepares and accepts X before its learner notice is
    # lost. This establishes both the durable votes and ballot-1 promise state.
    _emit_prepare_round(
        messages,
        promises,
        epoch=0,
        slots=[1],
        pair=old_quorum,
        round_id="old-prepare",
    )
    _emit_accept_round(
        messages,
        promises,
        epoch=0,
        slot=1,
        pair=old_quorum,
        round_id="old-accept-X",
    )
    votes.extend(_acceptance_rows(1, 1, old_quorum, "X"))
    notification = {"slot": 1, "ballot": 1, "value": "X", "delivered": False}

    proposer = "P2"
    for voter in new_voters:
        messages.append(
            _message(
                phase="prepare",
                direction="request",
                source=proposer,
                destination=voter,
                acceptor=voter,
                slots=[1],
                ballot=2,
                round_id="recovery-prepare",
            )
        )
    responses = []
    for voter in new_voters:
        previous = promises.get((voter, 1), 0)
        if 2 < previous:
            raise ValueError("recovery ballot is below an acceptor promise")
        promises[(voter, 1)] = 2
        highest = _highest_accepted(votes, voter, 1)
        response = {"acceptor": voter, "highest_accepted": highest}
        responses.append(response)
        messages.append(
            {
                **_message(
                    phase="prepare",
                    direction="reply",
                    source=voter,
                    destination=proposer,
                    acceptor=voter,
                    slots=[1],
                    ballot=2,
                    round_id="recovery-prepare",
                ),
                "highest_accepted": highest,
            }
        )
    accepted = [row["highest_accepted"] for row in responses if row["highest_accepted"]]
    highest_accepted = (
        max(accepted, key=lambda row: row["ballot"]) if accepted else None
    )
    proposed = (
        "Y" if prefer_fresh or highest_accepted is None else highest_accepted["value"]
    )
    proposals: dict[tuple[int, int], str] = {}
    record_proposal(proposals, 1, 2, proposed)

    _emit_accept_round(
        messages,
        promises,
        epoch=1,
        slot=1,
        pair=new_quorum,
        round_id="recovery-accept",
    )
    votes.extend(_acceptance_rows(1, 2, new_quorum, proposed))

    choices = vote_oracle(votes)
    choice_values = {value for slot, _ballot, value in choices if slot == 1}
    ballot_two_replies = [
        message
        for message in messages
        if message["round_id"] == "recovery-accept" and message["direction"] == "reply"
    ]
    notice = {
        "event": "learner-notification",
        "slot": 1,
        "ballot": 2,
        "value": proposed,
        "delivered": len({message["acceptor"] for message in ballot_two_replies}) >= 2,
        "acceptors": sorted({message["acceptor"] for message in ballot_two_replies}),
    }
    learner_events = [notification, notice]
    learner_state = None
    learner_state_before = learner_state
    for event in learner_events:
        if event["delivered"]:
            learner_state = event["value"]
    return {
        "old_quorum": old_quorum,
        "new_quorum": new_quorum,
        "notification_dropped": notification["delivered"] is False,
        "dropped_notification": notification,
        "learner_events": learner_events,
        "learner_state_before": learner_state_before,
        "learner_state_after": learner_state,
        "prepare_responses": responses,
        "proposed_value": proposed,
        "messages": messages,
        "accepted_votes": votes,
        "chosen_values": [list(choice) for choice in choices],
        "choice_safety_holds": len(choice_values) <= 1,
    }


def render_report() -> bytes:
    """Return canonical JSON containing only deterministic synthetic evidence."""
    masks = leader_change_masks()
    matrix_rows = []
    total_baseline_messages = total_shared_messages = 0
    total_baseline_promises = total_shared_promises = 0
    for mask in masks:
        baseline = simulate_policy("per-slot", mask)
        shared = simulate_policy("shared-prepare", mask)
        total_baseline_messages += baseline["message_count"]
        total_shared_messages += shared["message_count"]
        total_baseline_promises += baseline["promise_touches"]
        total_shared_promises += shared["promise_touches"]
        matrix_rows.append(
            {
                "mask": "".join(map(str, mask)),
                "source_label": "Synthetic comparison fixture: BENIGN_LAMPORT_SENTINEL",
                "baseline": baseline,
                "shared_prepare": shared,
                "saved_messages": baseline["message_count"] - shared["message_count"],
            }
        )
    recovery_rows = []
    for old in RECOVERY_QUORUMS:
        for new in RECOVERY_QUORUMS:
            if old == new:
                continue
            for mode, prefer_fresh in (
                ("safe-highest-accepted", False),
                ("faulty-fresh-value", True),
            ):
                recovery_rows.append(
                    {
                        "old_quorum": old,
                        "new_quorum": new,
                        "mode": mode,
                        "result": simulate_recovery(
                            old, new, prefer_fresh=prefer_fresh
                        ),
                    }
                )
    stable_row = matrix_rows[0]
    turnover_row = matrix_rows[-1]

    def recovery_witness(old: str, new: str, mode: str) -> dict[str, object]:
        match = next(
            row
            for row in recovery_rows
            if row["old_quorum"] == old
            and row["new_quorum"] == new
            and row["mode"] == mode
        )
        result = match["result"]
        choices = result["chosen_values"]
        unique_values = sorted({choice[2] for choice in choices})
        by_ballot = {
            str(ballot): sorted(
                vote["voter"]
                for vote in result["accepted_votes"]
                if vote["ballot"] == ballot
            )
            for ballot in (1, 2)
        }
        return {
            "old_quorum": old,
            "new_quorum": new,
            "mode": mode,
            "source_label": "Synthetic recovery fixture: BENIGN_LAMPORT_SENTINEL",
            "proposed_value": result["proposed_value"],
            "chosen_values": choices,
            "chosen_value_count": len(unique_values),
            "choice_safety_violation_count": max(0, len(unique_values) - 1),
            "learner_state_before": result["learner_state_before"],
            "learner_state_after": result["learner_state_after"],
            "learner_events": result["learner_events"],
            "accepted_voters_by_ballot": by_ballot,
        }

    witnesses = {
        "stable_leadership": {
            "mask": stable_row["mask"],
            "source_label": stable_row["source_label"],
            "baseline_messages": stable_row["baseline"]["message_count"],
            "shared_prepare_messages": stable_row["shared_prepare"]["message_count"],
            "saved_messages": stable_row["saved_messages"],
        },
        "high_turnover": {
            "mask": turnover_row["mask"],
            "source_label": turnover_row["source_label"],
            "baseline_messages": turnover_row["baseline"]["message_count"],
            "shared_prepare_messages": turnover_row["shared_prepare"]["message_count"],
            "saved_messages": turnover_row["saved_messages"],
        },
        "correct_recovery_ab_bc": recovery_witness("AB", "BC", "safe-highest-accepted"),
        "faulty_recovery_ab_bc": recovery_witness("AB", "BC", "faulty-fresh-value"),
    }
    report = {
        "format": FORMAT,
        "source_policy": "citation-only; generated synthetic protocol records only",
        "matrix_rows": matrix_rows,
        "witnesses": witnesses,
        "matrix_totals": {
            "baseline_messages": total_baseline_messages,
            "shared_prepare_messages": total_shared_messages,
            "baseline_promise_touches": total_baseline_promises,
            "shared_prepare_promise_touches": total_shared_promises,
        },
        "message_claims": {
            "shared_prepare_always_saves_messages": {
                "adj_supported_answer": stable_row["saved_messages"] > 0,
                "semantic_truth": all(row["saved_messages"] > 0 for row in matrix_rows),
                "witness_mask": stable_row["mask"],
                "baseline_messages": stable_row["baseline"]["message_count"],
                "shared_messages": stable_row["shared_prepare"]["message_count"],
                "saved_messages": stable_row["saved_messages"],
                "counterexample_mask": turnover_row["mask"],
            },
            "zero_saving_high_turnover": {
                "mask": turnover_row["mask"],
                "baseline_messages": turnover_row["baseline"]["message_count"],
                "shared_messages": turnover_row["shared_prepare"]["message_count"],
                "saved_messages": turnover_row["saved_messages"],
            },
        },
        "recovery_rows": recovery_rows,
        "limitations": [
            "message counts include directed prepare and accept requests and replies only",
            "promise touches count slot promises and are separate from messages",
            "the fixed in-process model is not a deployed distributed service",
            "no latency, throughput, replication catch-up, election or network behavior is modeled",
        ],
    }
    return (
        json.dumps(report, ensure_ascii=False, indent=2, sort_keys=True) + "\n"
    ).encode("utf-8")


def write_report() -> str:
    """Atomically write the fixed report and its current immutable snapshot."""
    report = render_report()
    digest = hashlib.sha256(report).hexdigest()
    snapshot = REPORT_DIR / "snapshots" / "sha256" / digest
    snapshot_rel = snapshot.relative_to(CODE_ROOT)
    report_rel = REPORT_PATH.relative_to(CODE_ROOT)
    atomic_write_beneath(CODE_ROOT, snapshot_rel, report)
    atomic_write_beneath(CODE_ROOT, report_rel, report)
    return digest


def check_outputs() -> str:
    """Verify exact report and snapshot bytes without writing either file."""
    expected = render_report()
    digest = hashlib.sha256(expected).hexdigest()
    snapshot_rel = (REPORT_DIR / "snapshots" / "sha256" / digest).relative_to(CODE_ROOT)
    report = read_beneath(CODE_ROOT, REPORT_PATH.relative_to(CODE_ROOT))
    snapshot = read_beneath(CODE_ROOT, snapshot_rel)
    if report != expected or snapshot != expected:
        raise ValueError("Lamport synthetic report or digest snapshot is stale")
    return digest


if __name__ == "__main__":
    if sys.argv[1:] == ["--check"]:
        print(f"Lamport report matches canonical bytes {check_outputs()}")
    elif not sys.argv[1:]:
        print(f"Wrote Lamport synthetic report {write_report()}")
    else:
        raise SystemExit("usage: lamport_parliament_experiment.py [--check]")
