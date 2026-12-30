"""Independent graph oracle and comparison-cost tests for vector timestamps."""

from __future__ import annotations

import hashlib
import json
import tempfile
from collections import deque
from itertools import permutations
from pathlib import Path

from coding_adventures_test_bootstrap import PASS, Suite, raises, run_main
from fidge_mattern_vector_experiment import (
    BASELINE_VECTORS,
    CAUSAL_EDGES,
    EVENT_IDS,
    compare_full,
    compare_short_circuit,
    enumerate_interleavings,
    render_report,
    vectors_for_interleaving,
    write_report,
)
from fidge_mattern_vector_experiment_adj import (
    OUTPUT_NAMES,
    check_outputs,
    render_from,
    write_adj_outputs,
)

EXPECTED_EVENT_IDS = ("A1", "A2", "B1", "B2", "C1", "C2", "D1", "D2")
EXPECTED_EDGES = (
    ("A1", "A2"),
    ("A1", "B1"),
    ("B1", "B2"),
    ("B2", "C2"),
    ("C1", "C2"),
    ("C1", "D2"),
    ("D1", "D2"),
)
EXPECTED_VECTORS = {
    "A1": (1, 0, 0, 0),
    "A2": (2, 0, 0, 0),
    "B1": (1, 1, 0, 0),
    "B2": (1, 2, 0, 0),
    "C1": (0, 0, 1, 0),
    "C2": (1, 2, 2, 0),
    "D1": (0, 0, 0, 1),
    "D2": (0, 0, 1, 2),
}


def _graph_reaches(edges, start: str, target: str) -> bool:
    """Derive event order from adjacency only, never from vector values."""
    successors: dict[str, list[str]] = {}
    for before, after in edges:
        successors.setdefault(before, []).append(after)
    pending = deque(successors.get(start, ()))
    seen: set[str] = set()
    while pending:
        event = pending.popleft()
        if event == target:
            return True
        if event not in seen:
            seen.add(event)
            pending.extend(successors.get(event, ()))
    return False


def _graph_relation(edges, left: str, right: str) -> str:
    if left == right:
        return "equal"
    if _graph_reaches(edges, left, right):
        return "before"
    if _graph_reaches(edges, right, left):
        return "after"
    return "concurrent"


def _short_probe_oracle(left, right) -> int:
    less = greater = False
    probes = 0
    for a, b in zip(left, right, strict=True):
        probes += 1
        less = less or a < b
        greater = greater or a > b
        if less and greater:
            break
    return probes


def _baseline_matches_full_order_and_cost(_ctx):
    expected = {
        "A1": (1, 0, 0, 0),
        "B1": (0, 1, 0, 0),
        "C1": (0, 0, 1, 0),
        "D1": (0, 0, 0, 1),
    }
    assert BASELINE_VECTORS == expected
    graph_edges = ()
    full_pairs = short_pairs = 0
    for left_id, left in expected.items():
        for right_id, right in expected.items():
            truth = _graph_relation(graph_edges, left_id, right_id)
            full = compare_full(left, right)
            short = compare_short_circuit(left, right)
            assert full["relation"] == short["relation"] == truth
            assert full["comparison_probes"] == 4
            full_pairs += full["comparison_probes"]
            short_pairs += short["comparison_probes"]
    assert (full_pairs, short_pairs, full_pairs - short_pairs) == (64, 56, 8)
    early = compare_short_circuit(expected["A1"], expected["B1"])
    late = compare_short_circuit(expected["C1"], expected["D1"])
    assert (early["relation"], early["comparison_probes"]) == ("concurrent", 2)
    assert (late["relation"], late["comparison_probes"]) == ("concurrent", 4)
    return PASS


def _all_causal_interleavings_match_independent_graph_oracle(_ctx):
    assert EVENT_IDS == EXPECTED_EVENT_IDS
    assert CAUSAL_EDGES == EXPECTED_EDGES
    runs = tuple(enumerate_interleavings())
    assert len(runs) == 407
    assert len(set(runs)) == len(runs)
    independently_valid_orders = {
        order
        for order in permutations(EXPECTED_EVENT_IDS)
        if all(
            order.index(before) < order.index(after) for before, after in EXPECTED_EDGES
        )
    }
    assert set(runs) == independently_valid_orders
    assert len(independently_valid_orders) == 407
    assert list(runs) == sorted(runs)
    for order in runs:
        assert len(order) == len(EXPECTED_EVENT_IDS)
        positions = {event_id: index for index, event_id in enumerate(order)}
        assert set(positions) == set(EXPECTED_EVENT_IDS)
        for before, after in EXPECTED_EDGES:
            assert positions[before] < positions[after]
        actual_vectors = vectors_for_interleaving(order)
        assert actual_vectors == EXPECTED_VECTORS
        relation_counts = {"equal": 0, "before": 0, "after": 0, "concurrent": 0}
        full_pairs = short_pairs = 0
        for left_id, left in actual_vectors.items():
            for right_id, right in actual_vectors.items():
                truth = _graph_relation(EXPECTED_EDGES, left_id, right_id)
                full = compare_full(left, right)
                short = compare_short_circuit(left, right)
                assert full["relation"] == truth
                assert short["relation"] == truth
                relation_counts[truth] += 1
                full_pairs += full["comparison_probes"]
                short_pairs += short["comparison_probes"]
        assert relation_counts == {
            "equal": 8,
            "before": 10,
            "after": 10,
            "concurrent": 36,
        }
        assert (full_pairs, short_pairs) == (256, 228)
    return PASS


def _mutated_vector_controls_keep_graph_ground_truth_fixed(_ctx):
    graph_edges = EXPECTED_EDGES
    good = dict(EXPECTED_VECTORS)
    assert _graph_relation(graph_edges, "A1", "C2") == "before"
    assert compare_full(good["A1"], good["C2"])["relation"] == "before"

    omitted_relay_merge = dict(good)
    omitted_relay_merge["C2"] = (0, 0, 2, 0)
    assert (
        compare_full(omitted_relay_merge["A1"], omitted_relay_merge["C2"])["relation"]
        == "concurrent"
    )
    assert _graph_relation(graph_edges, "A1", "C2") == "before"

    stale_local_successor = dict(good)
    stale_local_successor["A2"] = stale_local_successor["A1"]
    assert (
        compare_full(stale_local_successor["A1"], stale_local_successor["A2"])[
            "relation"
        ]
        == "equal"
    )
    assert _graph_relation(graph_edges, "A1", "A2") == "before"

    reversed_local_predecessor = dict(good)
    reversed_local_predecessor["A1"], reversed_local_predecessor["A2"] = (
        good["A2"],
        good["A1"],
    )
    assert (
        compare_full(
            reversed_local_predecessor["A1"], reversed_local_predecessor["A2"]
        )["relation"]
        == "after"
    )
    assert _graph_relation(graph_edges, "A1", "A2") == "before"

    perturbed_coordinate = dict(good)
    perturbed_coordinate["A2"] = (0, 0, 0, 0)
    assert (
        compare_full(perturbed_coordinate["A1"], perturbed_coordinate["A2"])["relation"]
        == "after"
    )
    assert _graph_relation(graph_edges, "A1", "A2") == "before"

    equal_vectors_for_distinct_ids = dict(good)
    equal_vectors_for_distinct_ids["C1"] = equal_vectors_for_distinct_ids["A1"]
    assert (
        compare_full(
            equal_vectors_for_distinct_ids["A1"], equal_vectors_for_distinct_ids["C1"]
        )["relation"]
        == "equal"
    )
    assert _graph_relation(graph_edges, "A1", "C1") == "concurrent"

    # This comparator mutant returns after the first nonzero coordinate. The
    # graph oracle remains independent and says the fixed C1/D1 pair is concurrent.
    left, right = BASELINE_VECTORS["C1"], BASELINE_VECTORS["D1"]
    probes = 0
    observed = "equal"
    for a, b in zip(left, right, strict=True):
        probes += 1
        if a < b:
            observed = "before"
            break
        if a > b:
            observed = "after"
            break
    assert _graph_relation(graph_edges, "C1", "D1") == "concurrent"
    assert (observed, probes) == ("after", 3)
    return PASS


def _serialized_report_binds_rows_to_independent_expectations(_ctx):
    report_bytes = render_report()
    assert report_bytes == render_report()
    assert report_bytes.endswith(b"\n")
    assert hashlib.sha256(report_bytes).hexdigest() not in report_bytes.decode("utf-8")
    report = json.loads(report_bytes)
    assert report["format"] == "fidge-mattern-vector-time-experiment/v1"

    baseline = report["baseline"]
    assert type(baseline["ordered_pairs"]) is int and baseline["ordered_pairs"] == 16
    assert baseline["full_comparison_probes"] == 64
    assert baseline["short_circuit_comparison_probes"] == 56
    assert baseline["saved_comparison_probes"] == 8
    baseline_rows = baseline["ordered_pair_rows"]
    assert len(baseline_rows) == 16
    expected_baseline_pairs = [
        (left_id, right_id, left, right)
        for left_id, left in BASELINE_VECTORS.items()
        for right_id, right in BASELINE_VECTORS.items()
    ]
    assert len(expected_baseline_pairs) == len(baseline_rows)
    for row, (left_id, right_id, left, right) in zip(
        baseline_rows, expected_baseline_pairs, strict=True
    ):
        assert type(row["left_event"]) is str and row["left_event"] == left_id
        assert type(row["right_event"]) is str and row["right_event"] == right_id
        assert type(row["scope"]) is str and row["scope"] == "baseline"
        assert type(row["source_label"]) is str
        assert (
            row["source_label"] == "Synthetic comparison fixture: BENIGN_FIDGE_SENTINEL"
        )
        assert all(type(value) is int for value in row["left_vector"])
        assert all(type(value) is int for value in row["right_vector"])
        assert row["left_vector"] == list(left)
        assert row["right_vector"] == list(right)
        truth = "equal" if left_id == right_id else "concurrent"
        assert row["graph_relation"] == truth
        assert row["full"]["relation"] == truth
        assert type(row["full"]["comparison_probes"]) is int
        assert row["full"]["comparison_probes"] == 4
        expected_short = _short_probe_oracle(left, right)
        assert row["short_circuit"]["relation"] == truth
        assert type(row["short_circuit"]["comparison_probes"]) is int
        assert row["short_circuit"]["comparison_probes"] == expected_short
        assert type(row["saved_comparison_probes"]) is int

    causal = report["causal_fixture"]
    assert (
        type(causal["linear_extensions"]) is int and causal["linear_extensions"] == 407
    )
    assert causal["ordered_pairs_per_schedule"] == 64
    assert causal["relation_counts_per_schedule"] == {
        "equal": 8,
        "before": 10,
        "after": 10,
        "concurrent": 36,
    }
    assert causal["full_comparison_probes_per_schedule"] == 256
    assert causal["short_circuit_comparison_probes_per_schedule"] == 228
    assert causal["saved_comparison_probes_per_schedule"] == 28
    assert causal["aggregate_full_comparison_probes"] == 256 * 407
    assert causal["aggregate_short_circuit_comparison_probes"] == 228 * 407
    assert causal["aggregate_saved_comparison_probes"] == 28 * 407
    causal_rows = causal["event_pair_rows"]
    assert len(causal_rows) == 64
    for row, (left_id, right_id) in zip(
        causal_rows,
        ((left, right) for left in EXPECTED_EVENT_IDS for right in EXPECTED_EVENT_IDS),
        strict=True,
    ):
        truth = _graph_relation(EXPECTED_EDGES, left_id, right_id)
        assert type(row["left_event"]) is str and row["left_event"] == left_id
        assert type(row["right_event"]) is str and row["right_event"] == right_id
        assert type(row["scope"]) is str and row["scope"] == "causal-fixture"
        assert type(row["source_label"]) is str
        assert (
            row["source_label"] == "Synthetic comparison fixture: BENIGN_FIDGE_SENTINEL"
        )
        assert row["graph_relation"] == truth
        assert row["left_vector"] == list(EXPECTED_VECTORS[left_id])
        assert row["right_vector"] == list(EXPECTED_VECTORS[right_id])
        assert row["full"]["relation"] == truth
        assert type(row["full"]["comparison_probes"]) is int
        assert row["full"]["comparison_probes"] == 4
        assert row["short_circuit"]["relation"] == truth
        assert type(row["short_circuit"]["comparison_probes"]) is int
        assert row["short_circuit"]["comparison_probes"] == _short_probe_oracle(
            EXPECTED_VECTORS[left_id], EXPECTED_VECTORS[right_id]
        )
        assert row["saved_comparison_probes"] == (
            4
            - _short_probe_oracle(EXPECTED_VECTORS[left_id], EXPECTED_VECTORS[right_id])
        )

    assert [claim["claim_id"] for claim in report["claims"]] == [
        "short_circuit_saves_for_every_concurrent_pair",
        "short_circuit_saves_two_for_early_ab_pair",
    ]
    assert report["claims"][0]["value"] is False
    assert report["claims"][0]["counterexample_pair"] == ["C1", "D1"]
    assert report["claims"][0]["saved_comparison_probes"] == 0
    assert report["claims"][1]["value"] is True
    assert report["claims"][1]["saved_comparison_probes"] == 2
    controls = report["adversarial_controls"]
    assert len(controls) == 6
    controls_by_id = {row["control_id"]: row for row in controls}
    assert set(controls_by_id) == {
        "omitted-transitive-message-merge",
        "stale-local-successor",
        "reversed-local-predecessor",
        "single-coordinate-perturbation",
        "equal-vector-distinct-ids",
        "single-sign-early-return",
    }
    expected_mutations = {
        "omitted-transitive-message-merge": ("A1", "C2", "before", "concurrent"),
        "stale-local-successor": ("A1", "A2", "before", "equal"),
        "reversed-local-predecessor": ("A1", "A2", "before", "after"),
        "single-coordinate-perturbation": ("A1", "A2", "before", "after"),
        "equal-vector-distinct-ids": ("A1", "C1", "concurrent", "equal"),
    }
    for control_id, (left_id, right_id, graph, mutated) in expected_mutations.items():
        row = controls_by_id[control_id]
        assert row["left_event"] == left_id and row["right_event"] == right_id
        assert row["graph_relation"] == graph
        assert row["mutated_vector_relation"] == mutated
        assert row["full_disagrees_with_graph"] is True
        assert row["short_disagrees_with_graph"] is True
    early_return = controls_by_id["single-sign-early-return"]
    assert early_return["control_kind"] == "incorrect-comparator"
    assert (early_return["left_event"], early_return["right_event"]) == ("C1", "D1")
    assert early_return["graph_relation"] == "concurrent"
    assert early_return["mutated_vector_relation"] == "after"
    assert type(early_return["probe_depth"]) is int
    assert early_return["probe_depth"] == 3
    assert early_return["comparator_disagrees_with_graph"] is True
    assert (
        compare_full(BASELINE_VECTORS["C1"], BASELINE_VECTORS["D1"])["relation"]
        == "concurrent"
    )
    assert (
        compare_short_circuit(BASELINE_VECTORS["C1"], BASELINE_VECTORS["D1"])[
            "relation"
        ]
        == "concurrent"
    )
    return PASS


def _writer_keeps_snapshot_and_rejects_symlinked_output(_ctx):
    expected = render_report()
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        output_dir = root / "papers" / "experiment"
        report_path, snapshot_path, digest = write_report(output_dir, trusted_root=root)
        assert hashlib.sha256(expected).hexdigest() == digest
        assert report_path.read_bytes() == snapshot_path.read_bytes() == expected
        assert snapshot_path.parent.name == "sha256"
        assert snapshot_path.parent.parent.name == "snapshots"
        assert snapshot_path.name == digest
        adj_paths = write_adj_outputs(expected, output_dir, trusted_root=root)
        assert len(adj_paths) == len(OUTPUT_NAMES)
        before_check = {
            path: (path.stat().st_size, path.stat().st_mtime_ns)
            for path in (report_path, snapshot_path, *adj_paths)
        }
        assert check_outputs(output_dir, trusted_root=root) == digest
        after_check = {
            path: (path.stat().st_size, path.stat().st_mtime_ns)
            for path in (report_path, snapshot_path, *adj_paths)
        }
        assert before_check == after_check
        adj_paths[-1].write_bytes(b"stale query")
        with raises(ValueError):
            check_outputs(output_dir, trusted_root=root)
        write_adj_outputs(expected, output_dir, trusted_root=root)
        kept = output_dir / "unrelated.txt"
        kept.write_bytes(b"preserved")
        report_path.unlink()
        outside = root / "outside.txt"
        outside.write_bytes(b"unchanged")
        report_path.symlink_to(outside)
        with raises(ValueError):
            write_report(output_dir, trusted_root=root)
        assert outside.read_bytes() == b"unchanged"
        assert kept.read_bytes() == b"preserved"
        assert report_path.is_symlink()

        # Every public path rejects lexical escape and a symlinked output
        # directory before touching the sibling sentinel.
        trusted_peer = root / "trusted-peer"
        outside_dir = root / "outside-root"
        trusted_peer.mkdir()
        outside_dir.mkdir()
        sentinel = outside_dir / "sentinel"
        sentinel.write_bytes(b"outside-preserved")
        peer_output = outside_dir / "experiment"
        peer_report, peer_snapshot, peer_digest = write_report(
            peer_output, trusted_root=outside_dir
        )
        peer_adj = write_adj_outputs(expected, peer_output, trusted_root=outside_dir)
        assert check_outputs(peer_output, trusted_root=outside_dir) == peer_digest
        assert peer_report.read_bytes() == peer_snapshot.read_bytes() == expected
        assert all(path.read_text() for path in peer_adj)

        escaped_targets = (
            peer_output,
            trusted_peer / ".." / "outside-root" / "experiment",
        )
        for escaped in escaped_targets:
            with raises(ValueError):
                write_report(escaped, trusted_root=trusted_peer)
            with raises(ValueError):
                write_adj_outputs(expected, escaped, trusted_root=trusted_peer)
            with raises(ValueError):
                check_outputs(escaped, trusted_root=trusted_peer)
            assert sentinel.read_bytes() == b"outside-preserved"

        linked = trusted_peer / "linked-experiment"
        linked.symlink_to(peer_output, target_is_directory=True)
        for public_call in (
            lambda: write_report(linked, trusted_root=trusted_peer),
            lambda: write_adj_outputs(expected, linked, trusted_root=trusted_peer),
            lambda: check_outputs(linked, trusted_root=trusted_peer),
        ):
            with raises(ValueError):
                public_call()
            assert sentinel.read_bytes() == b"outside-preserved"
        assert check_outputs(peer_output, trusted_root=outside_dir) == peer_digest
    return PASS


def _comparators_and_runner_reject_malformed_inputs(_ctx):
    with raises(ValueError):
        compare_full((1, 0, 0), (1, 0, 0, 0))
    with raises(ValueError):
        compare_short_circuit((True, 0, 0, 0), (0, 0, 0, 0))
    with raises(ValueError):
        compare_full((0, -1, 0, 0), (0, 0, 0, 0))
    with raises(ValueError):
        vectors_for_interleaving(("A1", "A1", "B1", "B2", "C1", "C2", "D1", "D2"))
    with raises(ValueError):
        vectors_for_interleaving(("A2", "A1", "B1", "B2", "C1", "C2", "D1", "D2"))
    return PASS


def _adj_inputs_pin_the_two_typed_counterexamples(_ctx):
    report = render_report()
    dictionary, rulebook, query = render_from(report)
    digest = hashlib.sha256(report).hexdigest()
    assert "short_circuit_saves_for_every_concurrent_pair" in dictionary
    assert "use fidge_mattern_vector_vocab" in rulebook
    assert "short_circuit_saves_for_every_concurrent_pair" in rulebook
    assert "late_pair_is_counterexample" in rulebook
    assert "short_circuit_saves_for_every_concurrent_pair" in query
    assert "late_pair_is_counterexample" in query
    assert "C1" in query and "D1" in query and "A1" in query and "B1" in query
    assert "BENIGN_FIDGE_SENTINEL" in report.decode("utf-8")
    assert "BENIGN_FIDGE_SENTINEL" in query
    assert f'snapshot "{digest}"' in query
    assert len(OUTPUT_NAMES) == 3

    changed = json.loads(report)
    early = next(
        row
        for row in changed["baseline"]["ordered_pair_rows"]
        if (row["left_event"], row["right_event"]) == ("A1", "B1")
    )
    early["saved_comparison_probes"] = 3
    with raises(ValueError):
        render_from((json.dumps(changed, indent=2, sort_keys=True) + "\n").encode())

    changed = json.loads(report)
    changed["baseline"]["ordered_pair_rows"].append(
        changed["baseline"]["ordered_pair_rows"][0]
    )
    with raises(ValueError):
        render_from((json.dumps(changed, indent=2, sort_keys=True) + "\n").encode())

    duplicate_key = report.replace(
        b'"format": "fidge-mattern-vector-time-experiment/v1",',
        b'"format": "fidge-mattern-vector-time-experiment/v1", '
        b'"format": "fidge-mattern-vector-time-experiment/v1",',
        1,
    )
    with raises(ValueError):
        render_from(duplicate_key)
    return PASS


def _citation_record_is_metadata_only_and_edition_specific(_ctx):
    citation_path = (
        Path(__file__).resolve().parents[2]
        / "specs"
        / "data"
        / "papers"
        / "citations"
        / "1988-fidge-mattern-vector-time.json"
    )
    citation = json.loads(citation_path.read_bytes())
    assert citation["full_text_included"] is False
    assert citation["rights_status"].startswith("citation-only;")
    assert citation["claims"] == []
    fidge, mattern = citation["publication_records"]
    assert fidge["date"] == "1988-02"
    assert fidge["pages"] == [56, 66]
    assert fidge["matched_copy_identity"]["bytes"] == 562011
    assert mattern["workshop_date"] == "1988-10"
    assert mattern["publication_year"] == 1989
    assert mattern["matched_copy_identity"]["bytes"] == 1255805
    assert "not asserted to be byte-identical" in mattern["edition_note"]
    return PASS


if __name__ == "__main__":
    suite = Suite()
    suite.add(
        "fidge-mattern/baseline-pair-counts", _baseline_matches_full_order_and_cost
    )
    suite.add(
        "fidge-mattern/causal-interleavings-and-graph-oracle",
        _all_causal_interleavings_match_independent_graph_oracle,
    )
    suite.add(
        "fidge-mattern/fixed-graph-mutated-vector-controls",
        _mutated_vector_controls_keep_graph_ground_truth_fixed,
    )
    suite.add(
        "fidge-mattern/serialized-report-independent-oracle",
        _serialized_report_binds_rows_to_independent_expectations,
    )
    suite.add(
        "fidge-mattern/safe-digest-snapshot-writer",
        _writer_keeps_snapshot_and_rejects_symlinked_output,
    )
    suite.add(
        "fidge-mattern/reject-malformed-inputs",
        _comparators_and_runner_reject_malformed_inputs,
    )
    suite.add(
        "fidge-mattern/adj-report-pins", _adj_inputs_pin_the_two_typed_counterexamples
    )
    suite.add(
        "fidge-mattern/citation-editions-and-rights",
        _citation_record_is_metadata_only_and_edition_specific,
    )
    raise SystemExit(run_main(suite))
