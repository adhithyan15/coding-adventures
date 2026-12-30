"""Independent tests for the synthetic Exokernel cache-admission study."""

from __future__ import annotations

import hashlib
import json
from pathlib import Path

from coding_adventures_test_bootstrap import PASS, Suite, raises, run_main
from exokernel_1995_cache_experiment import (
    REPORT_PATH,
    render_report,
    run_trace,
)
from exokernel_1995_cache_experiment_adj import check_outputs, render_from

TRACE_INPUTS = {
    "scan-reuse": (
        ("A", False),
        ("B", False),
        ("C", False),
        ("D", True),
        ("E", True),
        ("F", True),
        ("G", True),
        ("A", False),
        ("B", False),
        ("C", False),
    ),
    "hint-churn": (
        ("A", False),
        ("B", False),
        ("C", False),
        ("D", True),
        ("E", True),
        ("D", True),
        ("E", True),
        ("D", True),
        ("E", True),
    ),
    "plain-loop": tuple((page, False) for page in "ABCDEFGABC"),
    "tagged-hit": (
        ("A", False),
        ("B", False),
        ("A", True),
        ("C", False),
        ("B", False),
    ),
}

EXPECTED_MISSES = {
    "scan-reuse": ((10, 10, 10), (10, 7, 7)),
    "hint-churn": ((5, 5, 5), (9, 9, 9)),
    "plain-loop": ((10, 10, 10), (10, 10, 10)),
    "tagged-hit": ((4, 3, 3), (4, 3, 3)),
}
CAPACITIES = (2, 3, 4)
PAGE_BYTES = 64


def independent_oracle(trace, capacity, policy):
    """Compute expected bytes and recency from independent last-touch ranks."""
    last_touch = {}
    observations = []
    hits = misses = fills = evictions = 0
    for index, (page, hinted) in enumerate(trace, 1):
        hit = page in last_touch
        victim = None
        fill = False
        if hit:
            hits += 1
            # A hit is promoted under both policies, including a tagged hit.
            last_touch[page] = index
        else:
            misses += 1
            if not (policy == "no-admit" and hinted):
                if len(last_touch) == capacity:
                    victim = min(last_touch, key=last_touch.__getitem__)
                    del last_touch[victim]
                    evictions += 1
                last_touch[page] = index
                fills += 1
                fill = True
        payload = bytes((ord(page),)) * PAGE_BYTES
        observations.append(
            {
                "index": index,
                "page": page,
                "hinted": hinted,
                "hit": hit,
                "returned_sha256": hashlib.sha256(payload).hexdigest(),
                "resident_lru_to_mru": sorted(last_touch, key=last_touch.__getitem__),
                "fill": fill,
                "evicted": victim,
                "hint_decision": (
                    "bypass-no-admit"
                    if policy == "no-admit" and hinted and not hit
                    else "admit"
                    if not hit
                    else "promote-hit"
                ),
            }
        )
    return {
        "hits": hits,
        "misses": misses,
        "fills": fills,
        "evictions": evictions,
        "events": observations,
        "final_lru_to_mru": sorted(last_touch, key=last_touch.__getitem__),
    }


def assert_run_matches_oracle(run, expected):
    for field in ("hits", "misses", "fills", "evictions", "events"):
        assert run[field] == expected[field], f"{run['trace']}/{run['policy']}: {field}"
    assert run["final_lru_to_mru"] == expected["final_lru_to_mru"]


def matrix_matches_literal_misses_and_independent_byte_recency_oracle(_ctx):
    for trace_name, trace in TRACE_INPUTS.items():
        expected_lru, expected_hint = EXPECTED_MISSES[trace_name]
        for capacity_index, capacity in enumerate(CAPACITIES):
            for policy, expected_misses in (
                ("lru", expected_lru[capacity_index]),
                ("no-admit", expected_hint[capacity_index]),
            ):
                run = run_trace(trace_name, capacity, policy)
                expected = independent_oracle(trace, capacity, policy)
                assert_run_matches_oracle(run, expected)
                assert run["misses"] == expected_misses
                assert run["access_count"] == len(trace)
                assert len(run["events"]) == len(trace)
    return PASS


def dropped_read_and_skipped_promotion_controls_are_discriminating(_ctx):
    dropped = run_trace("scan-reuse", 3, "no-admit", fault="drop-first-hinted-read")
    expected = independent_oracle(TRACE_INPUTS["scan-reuse"], 3, "no-admit")
    first_tagged_miss = next(
        event for event in expected["events"] if event["hinted"] and not event["hit"]
    )
    dropped_event = dropped["events"][first_tagged_miss["index"] - 1]
    assert dropped_event["page"] == "D"
    assert dropped_event["returned_sha256"] is None
    assert (
        first_tagged_miss["returned_sha256"]
        == hashlib.sha256(b"D" * PAGE_BYTES).hexdigest()
    )
    assert dropped_event["hint_decision"] == "bypass-no-admit"
    assert dropped["events"] != expected["events"]

    correct = run_trace("tagged-hit", 2, "no-admit")
    mutant = run_trace("tagged-hit", 2, "no-admit", fault="skip-tagged-hit-promotion")
    assert correct["events"][-1]["page"] == mutant["events"][-1]["page"] == "B"
    assert correct["events"][-1]["hit"] is False
    assert mutant["events"][-1]["hit"] is True
    assert (
        correct["events"][-1]["returned_sha256"]
        == mutant["events"][-1]["returned_sha256"]
    )
    assert correct["events"][3]["evicted"] == "B"
    assert mutant["events"][3]["evicted"] == "A"
    return PASS


def serialized_report_binds_all_rows_and_named_claim_witnesses(_ctx):
    report_bytes = render_report()
    document = json.loads(report_bytes.decode("utf-8"))
    assert document["format"] == "exokernel-application-cache-experiment/v1"
    assert len(document["runs"]) == 24
    assert sum(len(run["events"]) for run in document["runs"]) == 204
    assert document["matrix_totals"]["lru_misses"] == 85
    assert document["matrix_totals"]["hinted_misses"] == 91
    assert document["matrix_totals"]["lru_fills"] == 85
    assert document["matrix_totals"]["hinted_fills"] == 61
    assert document["matrix_totals"]["lru_evictions"] == 50
    assert document["matrix_totals"]["hinted_evictions"] == 28
    assert document["matrix_totals"]["hinted_bypasses"] == 30
    assert document["claim_witnesses"]["positive_scan"]["misses_saved"] == 3
    assert document["claim_witnesses"]["harmful_stale_hints"]["extra_misses"] == 4
    assert document["claim_witnesses"]["capacity_two_scan_tie"]["misses_saved"] == 0
    assert (
        document["claim_witnesses"]["overbroad_never_harms"]["semantic_truth"] is False
    )
    assert document["controls"]["dropped_tagged_read"]["byte_match"] is False
    assert document["controls"]["skipped_tagged_hit_promotion"]["final_b_hit"] is True
    assert report_bytes == render_report()
    render_from(report_bytes)

    corrupted = json.loads(report_bytes.decode("utf-8"))
    corrupted["runs"][0]["events"][0]["returned_sha256"] = "0" * 64
    with raises(ValueError):
        render_from((json.dumps(corrupted, sort_keys=True, indent=2) + "\n").encode())
    with raises(ValueError):
        render_from(b'{"format":"x","format":"y"}')
    return PASS


def report_snapshot_adj_and_citation_are_canonical(_ctx):
    assert check_outputs()
    assert REPORT_PATH.read_bytes() == render_report()
    snapshot_files = list(REPORT_PATH.parent.glob("snapshots/sha256/*"))
    assert len(snapshot_files) == 1
    snapshot = snapshot_files[0]
    raw = snapshot.read_bytes()
    assert raw == REPORT_PATH.read_bytes()
    assert snapshot.name == hashlib.sha256(raw).hexdigest()
    citation = (
        Path(__file__).resolve().parents[2]
        / "specs/data/papers/citations/1995-exokernel-application-resource-management.json"
    )
    citation_doc = json.loads(citation.read_text(encoding="utf-8"))
    assert citation_doc["full_text_included"] is False
    assert citation_doc["rights_status"] == "citation-only"
    return PASS


if __name__ == "__main__":
    suite = Suite()
    suite.add(
        "exokernel/24-runs-independent-recourse-and-byte-oracle",
        matrix_matches_literal_misses_and_independent_byte_recency_oracle,
    )
    suite.add(
        "exokernel/dropped-read-and-tagged-hit-controls",
        dropped_read_and_skipped_promotion_controls_are_discriminating,
    )
    suite.add(
        "exokernel/serialized-report-and-independent-claims",
        serialized_report_binds_all_rows_and_named_claim_witnesses,
    )
    suite.add(
        "exokernel/canonical-report-snapshot-adj-and-citation",
        report_snapshot_adj_and_citation_are_canonical,
    )
    raise SystemExit(run_main(suite))
