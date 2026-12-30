"""Independent experiment tests for Lamport's shared-prepare study."""

from __future__ import annotations

import hashlib
import json
from itertools import product

from coding_adventures_test_bootstrap import PASS, Suite, raises, run_main
from lamport_parliament_experiment import (
    QUORUMS,
    REPORT_PATH,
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
        assert safe["learner_state_before"] is None
        assert safe["learner_state_after"] == "X"
        assert faulty["learner_state_before"] is None
        assert faulty["learner_state_after"] == "Y"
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
            for message in result["messages"]:
                assert message["from"] and message["to"] and message["acceptor"]
                if message["direction"] == "request":
                    assert message["to"] == message["acceptor"]
                else:
                    assert message["from"] == message["acceptor"]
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
        baseline = simulate_policy("per-slot", mask)
        shared = simulate_policy("shared-prepare", mask)
        assert row["baseline"] == baseline
        assert row["shared_prepare"] == shared
        assert (
            row["saved_messages"] == baseline["message_count"] - shared["message_count"]
        )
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
        "lamport/serialized-report-independent-oracle",
        _serialized_report_binds_every_mask_and_recovery_control,
    )
    raise SystemExit(run_main(suite))
