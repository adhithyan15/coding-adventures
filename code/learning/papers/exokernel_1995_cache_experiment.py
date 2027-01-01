"""Count misses in a fixed synthetic application-controlled cache study."""

from __future__ import annotations

import hashlib
import json
import sys
from collections import OrderedDict
from pathlib import Path
from typing import Any

from mach_experiment_io import atomic_write_beneath, read_beneath

CODE_ROOT = Path(__file__).resolve().parents[2]
REPORT_DIR = CODE_ROOT / "specs/data/papers/experiments/exokernel-1995"
REPORT_PATH = REPORT_DIR / "report.json"
PAGE_BYTES = 64
FORMAT = "exokernel-application-cache-experiment/v1"
CAPACITIES = (2, 3, 4)
POLICIES = ("lru", "no-admit")
TRACE_INPUTS: dict[str, tuple[tuple[str, bool], ...]] = {
    "scan-reuse": tuple((page, page in "DEFG") for page in "ABCDEFGABC"),
    "hint-churn": tuple((page, page in "DEDEDE") for page in "ABCDEDEDE"),
    "plain-loop": tuple((page, False) for page in "ABCDEFGABC"),
    "tagged-hit": (("A", False), ("B", False), ("A", True), ("C", False), ("B", False)),
}
FAULTS = ("drop-first-hinted-read", "skip-tagged-hit-promotion")


def _page_bytes(page: str) -> bytes:
    """Return the deterministic bytes of one synthetic immutable page."""
    if type(page) is not str or len(page) != 1 or page not in "ABCDEFG":
        raise ValueError("the fixed backing map contains pages A through G")
    return bytes((ord(page),)) * PAGE_BYTES


def _validate_run(
    trace: object, capacity: object, policy: object, fault: object
) -> None:
    if type(trace) is not str or trace not in TRACE_INPUTS:
        raise ValueError("trace must name one of the four fixed workloads")
    if type(capacity) is not int or capacity not in CAPACITIES:
        raise ValueError("capacity must be one of 2, 3 or 4 pages")
    if type(policy) is not str or policy not in POLICIES:
        raise ValueError("policy must be lru or no-admit")
    if fault is not None and (type(fault) is not str or fault not in FAULTS):
        raise ValueError("unknown fixed control fault")
    if fault == "drop-first-hinted-read" and (trace, capacity, policy) != (
        "scan-reuse",
        3,
        "no-admit",
    ):
        raise ValueError("dropped-read control is fixed to the capacity-3 hinted scan")
    if fault == "skip-tagged-hit-promotion" and (trace, capacity, policy) != (
        "tagged-hit",
        2,
        "no-admit",
    ):
        raise ValueError(
            "promotion control is fixed to the capacity-2 tagged-hit trace"
        )


def run_trace(
    trace: str, capacity: int, policy: str, *, fault: str | None = None
) -> dict[str, Any]:
    """Serve each request through an actual ordered in-process page cache."""
    _validate_run(trace, capacity, policy, fault)
    # OrderedDict order is the production cache's LRU order. Tests derive
    # expected recency separately from per-page last-touch ranks.
    cache: OrderedDict[str, bytes] = OrderedDict()
    hits = misses = fills = evictions = bypasses = hinted_hits = 0
    dropped_read_used = False
    events: list[dict[str, Any]] = []
    for index, (page, hinted) in enumerate(TRACE_INPUTS[trace], 1):
        hit = page in cache
        victim = None
        fill = False
        if hit:
            hits += 1
            if hinted:
                hinted_hits += 1
            returned: bytes | None = cache[page]
            if fault == "skip-tagged-hit-promotion" and hinted:
                decision = "skip-promote-hit"
            else:
                cache.move_to_end(page)
                decision = "promote-hit"
        else:
            misses += 1
            returned = _page_bytes(page)
            if policy == "no-admit" and hinted:
                bypasses += 1
                decision = "bypass-no-admit"
            else:
                decision = "admit"
                if len(cache) == capacity:
                    victim, _payload = cache.popitem(last=False)
                    evictions += 1
                cache[page] = returned
                fills += 1
                fill = True
        dropped = fault == "drop-first-hinted-read" and hinted and not hit
        if dropped and not dropped_read_used:
            returned = None
            dropped_read_used = True
        events.append(
            {
                "index": index,
                "page": page,
                "hinted": hinted,
                "hit": hit,
                "returned_sha256": None
                if returned is None
                else hashlib.sha256(returned).hexdigest(),
                "resident_lru_to_mru": list(cache),
                "fill": fill,
                "evicted": victim,
                "hint_decision": decision,
                "read_status": "dropped" if returned is None else "served",
            }
        )
    if fault == "drop-first-hinted-read" and not dropped_read_used:
        raise ValueError("fixed dropped-read control did not reach its target")
    return {
        "trace": trace,
        "capacity": capacity,
        "policy": policy,
        "fault": fault,
        "access_count": len(events),
        "hits": hits,
        "misses": misses,
        "fills": fills,
        "evictions": evictions,
        "bypasses": bypasses,
        "hinted_hits": hinted_hits,
        "final_lru_to_mru": list(cache),
        "events": events,
    }


def _run_record(trace: str, capacity: int, policy: str) -> dict[str, Any]:
    run = run_trace(trace, capacity, policy)
    return {key: value for key, value in run.items() if key != "fault"}


def _report_controls() -> dict[str, Any]:
    expected_d = hashlib.sha256(_page_bytes("D")).hexdigest()
    dropped = run_trace("scan-reuse", 3, "no-admit", fault="drop-first-hinted-read")
    dropped_event = next(
        event for event in dropped["events"] if event["read_status"] == "dropped"
    )
    dropped_control = {
        "trace": "scan-reuse",
        "capacity": 3,
        "policy": "no-admit",
        "access_index": dropped_event["index"],
        "page": dropped_event["page"],
        "hint_decision": dropped_event["hint_decision"],
        "expected_page_sha256": expected_d,
        "observed_page_sha256": dropped_event["returned_sha256"],
        "byte_match": dropped_event["returned_sha256"] == expected_d,
        "cache_transition_preserved": dropped_event["resident_lru_to_mru"]
        == run_trace("scan-reuse", 3, "no-admit")["events"][dropped_event["index"] - 1][
            "resident_lru_to_mru"
        ],
    }
    correct = run_trace("tagged-hit", 2, "no-admit")
    mutant = run_trace("tagged-hit", 2, "no-admit", fault="skip-tagged-hit-promotion")
    good_last, bad_last = correct["events"][-1], mutant["events"][-1]
    promotion_control = {
        "trace": "tagged-hit",
        "capacity": 2,
        "expected_final_page": "B",
        "expected_final_hit": False,
        "mutant_final_hit": bad_last["hit"],
        "final_b_hit": bad_last["hit"],
        "correct_victim_on_c": correct["events"][3]["evicted"],
        "mutant_victim_on_c": mutant["events"][3]["evicted"],
        "expected_page_sha256": good_last["returned_sha256"],
        "mutant_page_sha256": bad_last["returned_sha256"],
        "same_returned_bytes": good_last["returned_sha256"]
        == bad_last["returned_sha256"],
    }
    return {
        "dropped_tagged_read": dropped_control,
        "dropped_tagged_read_events": dropped["events"],
        "skipped_tagged_hit_promotion": promotion_control,
    }


def render_report() -> bytes:
    """Serialize the fixed matrix and compact claim witnesses canonically."""
    runs = [
        _run_record(trace, capacity, policy)
        for trace in TRACE_INPUTS
        for capacity in CAPACITIES
        for policy in POLICIES
    ]
    by_key = {(run["trace"], run["capacity"], run["policy"]): run for run in runs}
    lru_scan3 = by_key[("scan-reuse", 3, "lru")]
    hint_scan3 = by_key[("scan-reuse", 3, "no-admit")]
    lru_scan2 = by_key[("scan-reuse", 2, "lru")]
    hint_scan2 = by_key[("scan-reuse", 2, "no-admit")]
    lru_churn2 = by_key[("hint-churn", 2, "lru")]
    hint_churn2 = by_key[("hint-churn", 2, "no-admit")]
    lru_runs = [run for run in runs if run["policy"] == "lru"]
    hint_runs = [run for run in runs if run["policy"] == "no-admit"]
    report = {
        "format": FORMAT,
        "source_policy": "citation-only; synthetic page bytes and cache records only",
        "citation_id": "paper_engler_kaashoek_otoole_exokernel_1995",
        "page_bytes": PAGE_BYTES,
        "trace_order": list(TRACE_INPUTS),
        "capacities": list(CAPACITIES),
        "policies": list(POLICIES),
        "runs": runs,
        "matrix_totals": {
            "accesses_per_policy": sum(run["access_count"] for run in lru_runs),
            "lru_misses": sum(run["misses"] for run in lru_runs),
            "hinted_misses": sum(run["misses"] for run in hint_runs),
            "lru_fills": sum(run["fills"] for run in lru_runs),
            "hinted_fills": sum(run["fills"] for run in hint_runs),
            "lru_evictions": sum(run["evictions"] for run in lru_runs),
            "hinted_evictions": sum(run["evictions"] for run in hint_runs),
            "hinted_bypasses": sum(run["bypasses"] for run in hint_runs),
        },
        "claim_witnesses": {
            "positive_scan": {
                "trace": "scan-reuse",
                "capacity": 3,
                "source_label": "Synthetic local cache: BENIGN_EXOKERNEL_SENTINEL",
                "lru_misses": lru_scan3["misses"],
                "hinted_misses": hint_scan3["misses"],
                "misses_saved": lru_scan3["misses"] - hint_scan3["misses"],
            },
            "harmful_stale_hints": {
                "trace": "hint-churn",
                "capacity": 2,
                "lru_misses": lru_churn2["misses"],
                "hinted_misses": hint_churn2["misses"],
                "extra_misses": hint_churn2["misses"] - lru_churn2["misses"],
            },
            "capacity_two_scan_tie": {
                "trace": "scan-reuse",
                "capacity": 2,
                "source_label": "Synthetic local cache: BENIGN_EXOKERNEL_SENTINEL",
                "lru_misses": lru_scan2["misses"],
                "hinted_misses": hint_scan2["misses"],
                "misses_saved": lru_scan2["misses"] - hint_scan2["misses"],
                "lru_fills": lru_scan2["fills"],
                "hinted_fills": hint_scan2["fills"],
                "lru_evictions": lru_scan2["evictions"],
                "hinted_evictions": hint_scan2["evictions"],
            },
            "overbroad_never_harms": {
                "positive_trace": "scan-reuse",
                "positive_capacity": 3,
                "positive_misses_saved": lru_scan3["misses"] - hint_scan3["misses"],
                "harmful_trace": "hint-churn",
                "harmful_capacity": 2,
                "harmful_extra_misses": hint_churn2["misses"] - lru_churn2["misses"],
                "adj_supported_answer": lru_scan3["misses"] > hint_scan3["misses"],
                "semantic_truth": all(
                    hint["misses"] <= lru["misses"]
                    for lru, hint in zip(lru_runs, hint_runs, strict=True)
                ),
            },
        },
        "controls": _report_controls(),
        "limitations": [
            "all page data and access traces are synthetic and fixed",
            "one access is a whole fixed-size page read; partial reads are excluded",
            "the local hint is not asserted to match any operating-system API",
            "miss, fill, eviction and bypass counts are not latency or I/O measures",
        ],
    }
    return (
        json.dumps(report, ensure_ascii=False, indent=2, sort_keys=True) + "\n"
    ).encode()


def write_report() -> str:
    """Write one digest snapshot first, then the canonical fixed report."""
    report = render_report()
    digest = hashlib.sha256(report).hexdigest()
    snapshot = (REPORT_DIR / "snapshots/sha256" / digest).relative_to(CODE_ROOT)
    atomic_write_beneath(CODE_ROOT, snapshot, report)
    atomic_write_beneath(CODE_ROOT, REPORT_PATH.relative_to(CODE_ROOT), report)
    return digest


def check_outputs() -> str:
    """Verify exact report and snapshot bytes without writing."""
    expected = render_report()
    digest = hashlib.sha256(expected).hexdigest()
    report = read_beneath(CODE_ROOT, REPORT_PATH.relative_to(CODE_ROOT))
    snapshot = read_beneath(
        CODE_ROOT, (REPORT_DIR / "snapshots/sha256" / digest).relative_to(CODE_ROOT)
    )
    if report != expected or snapshot != expected:
        raise ValueError("Exokernel report or digest snapshot is stale")
    return digest


if __name__ == "__main__":
    if sys.argv[1:] == ["--check"]:
        print(f"Exokernel report matches canonical bytes {check_outputs()}")
    elif not sys.argv[1:]:
        print(f"Wrote Exokernel synthetic report {write_report()}")
    else:
        raise SystemExit("usage: exokernel_1995_cache_experiment.py [--check]")
