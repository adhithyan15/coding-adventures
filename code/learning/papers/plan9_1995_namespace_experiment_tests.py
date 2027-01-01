"""Independent tests for fixed Plan 9-style ordered namespace views."""

from __future__ import annotations

import hashlib
import itertools
import json
from pathlib import Path

from coding_adventures_test_bootstrap import PASS, Suite, raises, run_main
from plan9_1995_namespace_experiment import REPORT_PATH, render_report, run_schedule
from plan9_1995_namespace_experiment_adj import check_outputs, render_from

SCHEDULES = tuple("".join(bits) for bits in itertools.product("AB", repeat=4))
NAMES = ("shared", "left-only", "right-only", "absent")
LITERAL_LOOKUPS = {
    "A": {
        "shared": ("L:shared", "L", ("L",)),
        "left-only": ("L:left-only", "L", ("L",)),
        "right-only": ("R:right-only", "R", ("L", "R")),
        "absent": (None, None, ("L", "R")),
    },
    "B": {
        "shared": ("R:shared", "R", ("R",)),
        "left-only": ("L:left-only", "L", ("R", "L")),
        "right-only": ("R:right-only", "R", ("R",)),
        "absent": (None, None, ("R", "L")),
    },
}


def independent_install_schedule(schedule, policy):
    """Derive install events only from the literal turn sequence."""
    events = []
    if policy == "serial":
        previous = None
        for turn, view in enumerate(schedule, 1):
            if view != previous:
                events.append({"turn": turn, "view": view})
            previous = view
    else:
        seen = set()
        for turn, view in enumerate(schedule, 1):
            if view not in seen:
                events.append({"turn": turn, "view": view})
                seen.add(view)
    return events


def independent_accesses(schedule):
    rows = []
    for turn, view in enumerate(schedule, 1):
        for name in NAMES:
            value, source, probes = LITERAL_LOOKUPS[view][name]
            rows.append(
                {
                    "turn": turn,
                    "requested_view": view,
                    "mapping_view": view,
                    "name": name,
                    "value": value,
                    "source_directory": source,
                    "directories_probed": list(probes),
                    "probe_count": len(probes),
                }
            )
    return rows


def assert_run_matches_literals(run, schedule, policy):
    installs = independent_install_schedule(schedule, policy)
    assert run["schedule"] == schedule
    assert run["policy"] == policy
    assert run["mapping_installs"] == installs
    assert run["installations"] == len(installs)
    assert run["peak_mappings"] == (1 if policy == "serial" else len(set(schedule)))
    assert run["accesses"] == independent_accesses(schedule)
    assert run["result_count"] == 16
    assert run["probe_count"] == 24


def all_schedules_match_literal_values_and_probe_sequences(_ctx):
    assert len(SCHEDULES) == 16
    for schedule in SCHEDULES:
        for policy in ("serial", "retained"):
            assert_run_matches_literals(
                run_schedule(schedule, policy), schedule, policy
            )
    serial = [run_schedule(schedule, "serial") for schedule in SCHEDULES]
    retained = [run_schedule(schedule, "retained") for schedule in SCHEDULES]
    assert sum(run["result_count"] for run in serial) == 256
    assert sum(run["result_count"] for run in retained) == 256
    assert sum(run["probe_count"] for run in serial) == 384
    assert sum(run["probe_count"] for run in retained) == 384
    assert sum(run["installations"] for run in serial) == 40
    assert sum(run["installations"] for run in retained) == 30
    assert all(run["peak_mappings"] == 1 for run in serial)
    assert all(run["peak_mappings"] == len(set(run["schedule"])) for run in retained)
    return PASS


def stale_reversed_and_early_miss_controls_are_distinct(_ctx):
    stale = run_schedule("ABAB", "serial", fault="stale-first-b-mapping")
    stale_shared = next(
        row for row in stale["accesses"] if row["turn"] == 2 and row["name"] == "shared"
    )
    assert stale_shared["requested_view"] == "B"
    assert stale_shared["mapping_view"] == "A"
    assert stale_shared["source_directory"] == "L"
    assert stale_shared["value"] == "L:shared"
    assert stale_shared["directories_probed"] == ["L"]
    assert stale["installations"] == 2

    reversed_view = run_schedule("ABAB", "retained", fault="reverse-b-precedence")
    reverse_shared = next(
        row
        for row in reversed_view["accesses"]
        if row["turn"] == 2 and row["name"] == "shared"
    )
    assert reverse_shared["mapping_view"] == "B"
    assert reverse_shared["source_directory"] == "L"
    assert reverse_shared["value"] == "L:shared"
    assert reverse_shared["directories_probed"] == ["L"]

    correct = run_schedule("ABAB", "retained")
    correct_left = next(
        row
        for row in correct["accesses"]
        if row["turn"] == 2 and row["name"] == "left-only"
    )
    correct_absent = next(
        row
        for row in correct["accesses"]
        if row["turn"] == 2 and row["name"] == "absent"
    )
    assert correct_left["value"] == "L:left-only"
    assert correct_left["directories_probed"] == ["R", "L"]
    assert correct_absent["value"] is None
    assert correct_absent["directories_probed"] == ["R", "L"]

    early = run_schedule("ABAB", "retained", fault="stop-after-first-miss")
    early_left = next(
        row
        for row in early["accesses"]
        if row["turn"] == 2 and row["name"] == "left-only"
    )
    early_absent = next(
        row for row in early["accesses"] if row["turn"] == 2 and row["name"] == "absent"
    )
    assert early_left["value"] is None
    assert early_left["directories_probed"] == ["R"]
    assert early_left["probe_count"] == 1
    assert early_absent["value"] is None
    assert early_absent["directories_probed"] == ["R"]
    return PASS


def serialized_report_binds_every_schedule_and_named_witness(_ctx):
    raw = render_report()
    document = json.loads(raw.decode("utf-8"))
    expected_keys = set(SCHEDULES)
    actual_keys = [row["schedule"] for row in document["schedules"]]
    assert len(actual_keys) == len(set(actual_keys)) == 16
    assert set(actual_keys) == expected_keys
    for row in document["schedules"]:
        assert_run_matches_literals(row["serial"], row["schedule"], "serial")
        assert_run_matches_literals(row["retained"], row["schedule"], "retained")
    assert document["results_per_policy"] == 256
    assert document["probes_per_policy"] == 384
    assert document["total_serial_installations"] == 40
    assert document["total_retained_installations"] == 30
    assert document["witnesses"]["abab_positive"]["installations_saved"] == 2
    assert document["witnesses"]["aabb_tie"]["installations_saved"] == 0
    assert document["witnesses"]["always_reduces"]["semantic_truth"] is False
    assert (
        "BENIGN_PLAN9_NAMESPACE_SENTINEL"
        in document["witnesses"]["abab_positive"]["source_label"]
    )
    assert (
        document["controls"]["stale_first_b_mapping"]["wrong_shared_value"]
        == "L:shared"
    )
    assert (
        document["controls"]["reverse_b_precedence"]["wrong_shared_value"] == "L:shared"
    )
    assert (
        document["controls"]["stop_early_left_only"]["expected_value"] == "L:left-only"
    )
    assert document["controls"]["stop_early_left_only"]["observed_value"] is None
    assert raw == render_report()
    render_from(raw)

    changed = json.loads(raw.decode("utf-8"))
    changed["schedules"][0]["serial"]["accesses"][0]["value"] = "wrong"
    with raises(ValueError):
        render_from((json.dumps(changed, sort_keys=True, indent=2) + "\n").encode())
    changed = json.loads(raw.decode("utf-8"))
    changed["witnesses"]["always_reduces"]["semantic_truth"] = True
    with raises(ValueError):
        render_from((json.dumps(changed, sort_keys=True, indent=2) + "\n").encode())
    duplicate_key = raw.replace(
        b'  "format": "plan9-ordered-namespace-experiment/v1",',
        b'  "format": "plan9-ordered-namespace-experiment/v1",\n  "format": "plan9-ordered-namespace-experiment/v1",',
        1,
    )
    with raises(ValueError):
        render_from(duplicate_key)
    bool_for_int = raw.replace(
        b'"serial_installations": 4', b'"serial_installations": true', 1
    )
    with raises(ValueError):
        render_from(bool_for_int)
    with raises(ValueError):
        render_from(b'{"format":"x","format":"y"}')
    return PASS


def canonical_snapshot_adj_and_citation_are_pinned(_ctx):
    assert check_outputs()
    raw = REPORT_PATH.read_bytes()
    assert raw == render_report()
    snapshots = list(REPORT_PATH.parent.glob("snapshots/sha256/*"))
    assert len(snapshots) == 1
    assert snapshots[0].name == hashlib.sha256(raw).hexdigest()
    assert snapshots[0].read_bytes() == raw
    citation = (
        Path(__file__).resolve().parents[2]
        / "specs/data/papers/citations/1995-plan9-from-bell-labs.json"
    )
    metadata = json.loads(citation.read_text(encoding="utf-8"))
    assert metadata["full_text_included"] is False
    assert metadata["rights_status"] == "citation-only"
    paper = metadata["publication_records"][0]
    assert paper["verified_copy_identity"] == {
        "bytes": 2048548,
        "sha256": "2b5552075f8b9368dd0a3110d3b12d7356aabd61a15f7bdc6ea209988318a29e",
    }
    return PASS


if __name__ == "__main__":
    suite = Suite()
    suite.add(
        "plan9/16-schedules-literal-values-and-probes",
        all_schedules_match_literal_values_and_probe_sequences,
    )
    suite.add(
        "plan9/stale-reversed-and-early-miss-controls",
        stale_reversed_and_early_miss_controls_are_distinct,
    )
    suite.add(
        "plan9/serialized-report-exact-schedule-and-witnesses",
        serialized_report_binds_every_schedule_and_named_witness,
    )
    suite.add(
        "plan9/canonical-snapshot-adj-citation",
        canonical_snapshot_adj_and_citation_are_pinned,
    )
    raise SystemExit(run_main(suite))
