"""Independent experiment tests for Lamport's shared-prepare study."""

from __future__ import annotations

import hashlib
import json
from itertools import product

from coding_adventures_test_bootstrap import PASS, Suite, raises, run_main
from lamport_parliament_experiment import (
    QUORUMS,
    REPORT_PATH,
    _emit_accept_round,
    _emit_prepare_round,
    leader_change_masks,
    record_proposal,
    render_report,
    simulate_policy,
    simulate_recovery,
    vote_oracle,
)
from lamport_parliament_experiment_adj import check_outputs, render_from


def _independent_chosen(votes):
    """Derive chosen values from distinct voters, without the model oracle."""
    groups = {}
    for row in votes:
        key = (row["slot"], row["ballot"], row["value"])
        groups.setdefault(key, set()).add(row["voter"])
    return sorted(
        (slot, ballot, value)
        for (slot, ballot, value), voters in groups.items()
        if len(voters) >= 2
    )


def _matrix_emits_expected_traffic_and_promise_touches(_ctx):
    expected_masks = [tuple(bits) for bits in product((0, 1), repeat=3)]
    assert leader_change_masks() == expected_masks
    assert QUORUMS == ("AB", "BC", "CA", "AB")
    for mask in expected_masks:
        change_count = sum(mask)
        epochs = 1 + change_count
        baseline = simulate_policy("per-slot", mask)
        shared = simulate_policy("shared-prepare", mask)
        assert baseline["mask"] == shared["mask"] == "".join(map(str, mask))
        assert baseline["epoch_count"] == shared["epoch_count"] == epochs
        assert len(baseline["messages"]) == baseline["message_count"] == 32
        assert len(shared["messages"]) == shared["message_count"] == 16 + 4 * epochs
        for run in (baseline, shared):
            assert sum(row["phase"] == "prepare" for row in run["messages"]) == (
                16 if run["policy"] == "per-slot" else 4 * epochs
            )
            assert sum(row["phase"] == "accept" for row in run["messages"]) == 16
            assert all(
                row["direction"] in ("request", "reply") for row in run["messages"]
            )
            rounds = {}
            for index, message in enumerate(run["messages"]):
                rounds.setdefault(message["round_id"], []).append((index, message))
            for round_messages in rounds.values():
                entries = [message for _, message in round_messages]
                requests = [
                    entry for entry in entries if entry["direction"] == "request"
                ]
                replies = [entry for entry in entries if entry["direction"] == "reply"]
                expected_epoch = requests[0]["ballot"] - 1
                expected_pair = set(QUORUMS[expected_epoch])
                assert len(requests) == len(replies) == 2
                assert {entry["acceptor"] for entry in requests} == expected_pair
                assert {entry["acceptor"] for entry in replies} == expected_pair
                for entry in requests:
                    assert entry["from"] == f"P{entry['ballot']}"
                    assert entry["to"] == entry["acceptor"]
                for entry in replies:
                    assert entry["from"] == entry["acceptor"]
                    assert entry["to"] == f"P{entry['ballot']}"
            for index, message in enumerate(run["messages"]):
                if message["phase"] != "accept":
                    continue
                slot = message["slots"][0]
                prior_promises = [
                    prior["ballot"]
                    for prior in run["messages"][:index]
                    if prior["phase"] == "prepare"
                    and prior["direction"] == "reply"
                    and prior["acceptor"] == message["acceptor"]
                    and slot in prior["slots"]
                ]
                assert prior_promises and max(prior_promises) == message["ballot"]
            assert (
                sum(
                    len(row["slots"])
                    for row in run["messages"]
                    if row["phase"] == "prepare" and row["direction"] == "reply"
                )
                == run["promise_touches"]
            )
        expected_shared_promises = 2 * (4 + 3 * mask[0] + 2 * mask[1] + mask[2])
        assert baseline["promise_touches"] == 8
        assert shared["promise_touches"] == expected_shared_promises
        for run in (baseline, shared):
            epochs_by_slot = []
            epoch = 0
            for index in range(4):
                if index and mask[index - 1]:
                    epoch += 1
                epochs_by_slot.append(epoch)
            expected_rounds = []
            epoch_starts = {
                index
                for index, value in enumerate(epochs_by_slot)
                if index == 0 or value != epochs_by_slot[index - 1]
            }
            for index, slot in enumerate(range(1, 5)):
                current_epoch = epochs_by_slot[index]
                pair = QUORUMS[current_epoch]
                if run["policy"] == "per-slot" or index in epoch_starts:
                    covered = (
                        [slot] if run["policy"] == "per-slot" else list(range(slot, 5))
                    )
                    round_id = (
                        f"prepare-slot-{slot}"
                        if run["policy"] == "per-slot"
                        else f"prepare-epoch-{current_epoch + 1}"
                    )
                    expected_rounds.append(
                        ("prepare", round_id, current_epoch + 1, covered, set(pair))
                    )
                expected_rounds.append(
                    (
                        "accept",
                        f"accept-slot-{slot}",
                        current_epoch + 1,
                        [slot],
                        set(pair),
                    )
                )
            round_id_order = []
            for message in run["messages"]:
                if not round_id_order or round_id_order[-1] != message["round_id"]:
                    round_id_order.append(message["round_id"])
            assert round_id_order == [item[1] for item in expected_rounds]
            for expected_round in expected_rounds:
                phase, round_id, ballot, slots, pair = expected_round
                entries = [
                    message
                    for message in run["messages"]
                    if message["round_id"] == round_id
                ]
                assert len(entries) == 4
                assert {entry["phase"] for entry in entries} == {phase}
                assert {entry["ballot"] for entry in entries} == {ballot}
                assert {tuple(entry["slots"]) for entry in entries} == {tuple(slots)}
                assert {entry["acceptor"] for entry in entries} == pair
            promises = {}
            for message in run["messages"]:
                if message["phase"] == "prepare" and message["direction"] == "reply":
                    for slot in message["slots"]:
                        key = (message["acceptor"], slot)
                        assert message["ballot"] >= promises.get(key, 0)
                        promises[key] = message["ballot"]
                if message["phase"] == "accept":
                    for slot in message["slots"]:
                        assert (
                            promises.get((message["acceptor"], slot))
                            == message["ballot"]
                        )
            assert len(run["accepted_votes"]) == 8
            for slot in range(1, 5):
                expected = [(slot, run["slot_ballots"][str(slot)], f"V{slot}")]
                assert (
                    _independent_chosen(
                        [vote for vote in run["accepted_votes"] if vote["slot"] == slot]
                    )
                    == expected
                )
                assert (
                    vote_oracle(
                        [vote for vote in run["accepted_votes"] if vote["slot"] == slot]
                    )
                    == expected
                )
    return PASS


def _all_six_recovery_quorum_transitions_preserve_or_expose_conflict(_ctx):
    expected_pairs = {
        (old, new)
        for old in ("AB", "AC", "BC")
        for new in ("AB", "AC", "BC")
        if old != new
    }
    observed_pairs = set()
    for old_quorum, new_quorum in sorted(expected_pairs):
        safe = simulate_recovery(old_quorum, new_quorum, prefer_fresh=False)
        faulty = simulate_recovery(old_quorum, new_quorum, prefer_fresh=True)
        observed_pairs.add((safe["old_quorum"], safe["new_quorum"]))
        old_voters = set(old_quorum)
        new_voters = set(new_quorum)
        intersection = sorted(old_voters & new_voters)
        assert len(intersection) == 1
        assert safe["notification_dropped"] is True
        assert _independent_chosen(
            [vote for vote in safe["accepted_votes"] if vote["ballot"] == 1]
        ) == [(1, 1, "X")]
        assert safe["learner_state_before"] is None
        assert safe["learner_state_after"] == "X"
        assert faulty["learner_state_before"] is None
        assert faulty["learner_state_after"] == "Y"
        for result in (safe, faulty):
            assert result["learner_events"][0] == {
                "slot": 1,
                "ballot": 1,
                "value": "X",
                "delivered": False,
            }
            assert result["learner_events"][1]["event"] == "learner-notification"
            assert result["learner_events"][1]["delivered"] is True
            assert result["learner_events"][1]["value"] == result["proposed_value"]
            assert result["learner_events"][1]["acceptors"] == sorted(new_voters)
        assert safe["prepare_responses"] == faulty["prepare_responses"]
        assert any(
            reply["acceptor"] == intersection[0]
            and reply["highest_accepted"] == {"slot": 1, "ballot": 1, "value": "X"}
            for reply in safe["prepare_responses"]
        )
        assert safe["proposed_value"] == "X"
        for result in (safe, faulty):
            assert {
                vote["voter"]
                for vote in result["accepted_votes"]
                if vote["ballot"] == 1
            } == old_voters
            assert {
                vote["voter"]
                for vote in result["accepted_votes"]
                if vote["ballot"] == 2
            } == new_voters
            expected_pair_by_round = {
                "old-prepare": old_voters,
                "old-accept-X": old_voters,
                "recovery-prepare": new_voters,
                "recovery-accept": new_voters,
            }
            grouped = {}
            for index, message in enumerate(result["messages"]):
                assert message["from"] and message["to"] and message["acceptor"]
                grouped.setdefault(message["round_id"], []).append((index, message))
                if message["phase"] == "accept":
                    assert any(
                        prior["phase"] == "prepare"
                        and prior["direction"] == "reply"
                        and prior["acceptor"] == message["acceptor"]
                        and 1 in prior["slots"]
                        and prior["ballot"] == message["ballot"]
                        for prior in result["messages"][:index]
                    )
            assert set(grouped) == set(expected_pair_by_round)
            round_order = []
            for message in result["messages"]:
                if not round_order or round_order[-1] != message["round_id"]:
                    round_order.append(message["round_id"])
            assert round_order == [
                "old-prepare",
                "old-accept-X",
                "recovery-prepare",
                "recovery-accept",
            ]
            for round_id, round_messages in grouped.items():
                entries = [message for _, message in round_messages]
                requests = [
                    entry for entry in entries if entry["direction"] == "request"
                ]
                replies = [entry for entry in entries if entry["direction"] == "reply"]
                assert {
                    entry["acceptor"] for entry in requests
                } == expected_pair_by_round[round_id]
                assert {
                    entry["acceptor"] for entry in replies
                } == expected_pair_by_round[round_id]
                for entry in requests:
                    assert entry["from"] == f"P{entry['ballot']}"
                    assert entry["to"] == entry["acceptor"]
                for entry in replies:
                    assert entry["from"] == entry["acceptor"]
                    assert entry["to"] == f"P{entry['ballot']}"
        assert faulty["proposed_value"] == "Y"
        assert _independent_chosen(safe["accepted_votes"]) == [(1, 1, "X"), (1, 2, "X")]
        assert _independent_chosen(faulty["accepted_votes"]) == [
            (1, 1, "X"),
            (1, 2, "Y"),
        ]
        assert safe["choice_safety_holds"] is True
        assert faulty["choice_safety_holds"] is False
    assert observed_pairs == expected_pairs
    return PASS


def _vote_oracle_rejects_duplicate_quorum_and_ballot_conflict(_ctx):
    one_vote = [{"slot": 1, "ballot": 1, "value": "X", "voter": "A"}]
    assert vote_oracle(one_vote) == []
    assert vote_oracle(one_vote + [dict(one_vote[0])]) == []
    assert vote_oracle(
        one_vote + [{"slot": 1, "ballot": 1, "value": "X", "voter": "B"}]
    ) == [(1, 1, "X")]
    proposals = {}
    assert record_proposal(proposals, 1, 2, "X") == "X"
    assert record_proposal(proposals, 1, 2, "X") == "X"
    with raises(ValueError):
        record_proposal(proposals, 1, 2, "Y")
    assert proposals == {(1, 2): "X"}
    return PASS


def _stale_prepare_or_accept_rejects_without_partial_state_or_trace(_ctx):
    promises = {("A", 1): 1, ("B", 1): 3}
    messages = [{"existing": "trace-preserved"}]
    initial_promises = dict(promises)
    initial_messages = list(messages)
    with raises(ValueError):
        _emit_prepare_round(
            messages,
            promises,
            epoch=1,
            slots=[1, 2],
            pair="AB",
            round_id="stale-prepare",
        )
    assert promises == initial_promises
    assert messages == initial_messages

    promises = {("A", 1): 2, ("B", 1): 1}
    messages = [{"existing": "trace-preserved"}]
    initial_promises = dict(promises)
    initial_messages = list(messages)
    with raises(ValueError):
        _emit_accept_round(
            messages,
            promises,
            epoch=0,
            slot=1,
            pair="AB",
            round_id="stale-accept",
        )
    assert promises == initial_promises
    assert messages == initial_messages
    return PASS


def _serialized_report_binds_every_mask_and_recovery_control(_ctx):
    report_bytes = render_report()
    assert report_bytes == render_report()
    assert REPORT_PATH.read_bytes() == report_bytes
    digest = hashlib.sha256(report_bytes).hexdigest()
    report = json.loads(report_bytes)
    assert report["format"] == "lamport-part-time-parliament-experiment/v1"
    assert len(report["matrix_rows"]) == 8
    for row, mask in zip(report["matrix_rows"], leader_change_masks(), strict=True):
        assert type(row["mask"]) is str and row["mask"] == "".join(map(str, mask))
        assert (
            row["source_label"]
            == "Synthetic comparison fixture: BENIGN_LAMPORT_SENTINEL"
        )
        baseline = simulate_policy("per-slot", mask)
        shared = simulate_policy("shared-prepare", mask)
        assert row["baseline"] == baseline
        assert row["shared_prepare"] == shared
        assert (
            row["saved_messages"] == baseline["message_count"] - shared["message_count"]
        )
    stable_row = report["matrix_rows"][0]
    churn_row = report["matrix_rows"][-1]
    claims = report["message_claims"]
    assert claims["shared_prepare_always_saves_messages"] == {
        "adj_supported_answer": stable_row["saved_messages"] > 0,
        "semantic_truth": all(
            row["saved_messages"] > 0 for row in report["matrix_rows"]
        ),
        "witness_mask": stable_row["mask"],
        "baseline_messages": stable_row["baseline"]["message_count"],
        "shared_messages": stable_row["shared_prepare"]["message_count"],
        "saved_messages": stable_row["saved_messages"],
        "counterexample_mask": churn_row["mask"],
    }
    assert claims["shared_prepare_always_saves_messages"]["semantic_truth"] is False
    assert claims["zero_saving_high_turnover"] == {
        "mask": churn_row["mask"],
        "baseline_messages": churn_row["baseline"]["message_count"],
        "shared_messages": churn_row["shared_prepare"]["message_count"],
        "saved_messages": churn_row["saved_messages"],
    }
    assert report["matrix_totals"] == {
        "baseline_messages": 256,
        "shared_prepare_messages": 208,
        "baseline_promise_touches": 64,
        "shared_prepare_promise_touches": 112,
    }
    recovery = report["recovery_rows"]
    assert len(recovery) == 12
    recovery_keys = set()
    for row in recovery:
        key = (row["old_quorum"], row["new_quorum"], row["mode"])
        assert key not in recovery_keys
        recovery_keys.add(key)
        result = simulate_recovery(
            row["old_quorum"],
            row["new_quorum"],
            prefer_fresh=row["mode"] == "faulty-fresh-value",
        )
        assert row["result"] == result
    assert recovery_keys == {
        (old, new, mode)
        for old in ("AB", "AC", "BC")
        for new in ("AB", "AC", "BC")
        if old != new
        for mode in ("safe-highest-accepted", "faulty-fresh-value")
    }
    witnesses = report["witnesses"]
    assert witnesses["stable_leadership"] == {
        "mask": stable_row["mask"],
        "source_label": stable_row["source_label"],
        "baseline_messages": stable_row["baseline"]["message_count"],
        "shared_prepare_messages": stable_row["shared_prepare"]["message_count"],
        "saved_messages": stable_row["saved_messages"],
    }
    assert witnesses["high_turnover"] == {
        "mask": churn_row["mask"],
        "source_label": churn_row["source_label"],
        "baseline_messages": churn_row["baseline"]["message_count"],
        "shared_prepare_messages": churn_row["shared_prepare"]["message_count"],
        "saved_messages": churn_row["saved_messages"],
    }
    safe_witness = witnesses["correct_recovery_ab_bc"]
    faulty_witness = witnesses["faulty_recovery_ab_bc"]
    assert (
        safe_witness["source_label"]
        == faulty_witness["source_label"]
        == ("Synthetic recovery fixture: BENIGN_LAMPORT_SENTINEL")
    )
    assert safe_witness["chosen_values"] == [[1, 1, "X"], [1, 2, "X"]]
    assert safe_witness["chosen_value_count"] == 1
    assert safe_witness["choice_safety_violation_count"] == 0
    assert safe_witness["learner_state_before"] is None
    assert safe_witness["learner_state_after"] == "X"
    assert faulty_witness["chosen_values"] == [[1, 1, "X"], [1, 2, "Y"]]
    assert faulty_witness["chosen_value_count"] == 2
    assert faulty_witness["choice_safety_violation_count"] == 1
    assert faulty_witness["learner_state_before"] is None
    assert faulty_witness["learner_state_after"] == "Y"
    dictionary, rulebook, query = render_from(report_bytes)
    assert "shared_prepare_always_saves_messages" in dictionary
    assert "shared_prepare_always_saves_messages" in rulebook
    assert "correct_recovery_preserves_x" in rulebook
    assert "faulty_recovery_exposes_conflicting_chosen_values" in rulebook
    assert "zero_saving_high_turnover" in query
    assert "report_sha256" in (dictionary + rulebook + query)
    assert check_outputs() == digest
    return PASS


if __name__ == "__main__":
    suite = Suite()
    suite.add(
        "lamport/all-masks-emitted-traffic-and-promises",
        _matrix_emits_expected_traffic_and_promise_touches,
    )
    suite.add(
        "lamport/all-six-recovery-quorum-pairs",
        _all_six_recovery_quorum_transitions_preserve_or_expose_conflict,
    )
    suite.add(
        "lamport/duplicate-quorum-and-ballot-conflict",
        _vote_oracle_rejects_duplicate_quorum_and_ballot_conflict,
    )
    suite.add(
        "lamport/stale-rounds-are-atomic",
        _stale_prepare_or_accept_rejects_without_partial_state_or_trace,
    )
    suite.add(
        "lamport/serialized-report-independent-oracle",
        _serialized_report_binds_every_mask_and_recovery_control,
    )
    raise SystemExit(run_main(suite))
