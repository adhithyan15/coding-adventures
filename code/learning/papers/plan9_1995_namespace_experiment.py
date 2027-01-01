"""Compare serial and retained synthetic Plan 9-style namespace views."""

from __future__ import annotations

import argparse
import hashlib
import itertools
import json
import sys
from pathlib import Path
from typing import Any

from mach_experiment_io import atomic_write_beneath, read_beneath

CODE_ROOT = Path(__file__).resolve().parents[2]
REPORT_DIR = CODE_ROOT / "specs/data/papers/experiments/plan9-1995"
REPORT_PATH = REPORT_DIR / "report.json"
FORMAT = "plan9-ordered-namespace-experiment/v1"
NAMES = ("shared", "left-only", "right-only", "absent")
VIEW_ORDER = {"A": ("L", "R"), "B": ("R", "L")}
DIRECTORIES = {
    "L": {"shared": "L:shared", "left-only": "L:left-only"},
    "R": {"shared": "R:shared", "right-only": "R:right-only"},
}
SCHEDULES = tuple("".join(bits) for bits in itertools.product("AB", repeat=4))
POLICIES = ("serial", "retained")
FAULTS = (
    "stale-first-b-mapping",
    "reverse-b-precedence",
    "stop-after-first-miss",
)


def _validate(schedule: object, policy: object, fault: object) -> None:
    if type(schedule) is not str or schedule not in SCHEDULES:
        raise ValueError("schedule must be one of the 16 fixed four-turn A/B sequences")
    if type(policy) is not str or policy not in POLICIES:
        raise ValueError("policy must be serial or retained")
    if fault is not None and (type(fault) is not str or fault not in FAULTS):
        raise ValueError("unknown fixed namespace control")
    if fault == "stale-first-b-mapping" and (schedule, policy) != ("ABAB", "serial"):
        raise ValueError("stale mapping control is fixed to serial ABAB")
    if fault == "reverse-b-precedence" and (schedule, policy) != ("ABAB", "retained"):
        raise ValueError("precedence control is fixed to retained ABAB")
    if fault == "stop-after-first-miss" and (schedule, policy) != ("ABAB", "retained"):
        raise ValueError("early-miss control is fixed to retained ABAB")


def _lookup(order: tuple[str, ...], name: str, *, fault: str | None) -> dict[str, Any]:
    probes = []
    value = None
    source = None
    for directory in order:
        probes.append(directory)
        if name in DIRECTORIES[directory]:
            value = DIRECTORIES[directory][name]
            source = directory
            break
        if fault == "stop-after-first-miss":
            break
    return {
        "value": value,
        "source_directory": source,
        "directories_probed": list(probes),
        "probe_count": len(probes),
    }


def run_schedule(
    schedule: str, policy: str, *, fault: str | None = None
) -> dict[str, Any]:
    """Execute four turns with a serial or per-view mapping policy."""
    _validate(schedule, policy, fault)
    current_serial_view: str | None = None
    current_serial_order: tuple[str, ...] | None = None
    retained_views: dict[str, tuple[str, ...]] = {}
    installs: list[dict[str, Any]] = []
    accesses: list[dict[str, Any]] = []
    peak_mappings = 0
    stale_fault_used = False
    for turn, requested_view in enumerate(schedule, 1):
        if policy == "serial":
            if (
                fault == "stale-first-b-mapping"
                and requested_view == "B"
                and not stale_fault_used
            ):
                mapping_view = current_serial_view
                order = current_serial_order
                if mapping_view is None or order is None:
                    raise ValueError("stale B fixture has no old mapping to retain")
                stale_fault_used = True
            else:
                mapping_view = requested_view
                if current_serial_view != requested_view:
                    installs.append({"turn": turn, "view": requested_view})
                    current_serial_view = requested_view
                    current_serial_order = VIEW_ORDER[requested_view]
                order = current_serial_order
            peak_mappings = 1
        else:
            mapping_view = requested_view
            if requested_view not in retained_views:
                installs.append({"turn": turn, "view": requested_view})
                retained_views[requested_view] = VIEW_ORDER[requested_view]
            order = retained_views[requested_view]
            peak_mappings = max(peak_mappings, len(retained_views))
        if fault == "reverse-b-precedence" and mapping_view == "B":
            order = tuple(reversed(order))
        for name in NAMES:
            lookup_fault = fault
            if fault == "stop-after-first-miss" and not (
                turn == 2 and requested_view == "B"
            ):
                lookup_fault = None
            lookup = _lookup(order, name, fault=lookup_fault)
            accesses.append(
                {
                    "turn": turn,
                    "requested_view": requested_view,
                    "mapping_view": mapping_view,
                    "name": name,
                    **lookup,
                }
            )
    return {
        "schedule": schedule,
        "policy": policy,
        "fault": fault,
        "mapping_installs": installs,
        "installations": len(installs),
        "peak_mappings": peak_mappings,
        "result_count": len(accesses),
        "probe_count": sum(access["probe_count"] for access in accesses),
        "accesses": accesses,
    }


def _control_witnesses() -> dict[str, Any]:
    stale = run_schedule("ABAB", "serial", fault="stale-first-b-mapping")
    stale_shared = next(
        row for row in stale["accesses"] if row["turn"] == 2 and row["name"] == "shared"
    )
    reversed_run = run_schedule("ABAB", "retained", fault="reverse-b-precedence")
    reversed_shared = next(
        row
        for row in reversed_run["accesses"]
        if row["turn"] == 2 and row["name"] == "shared"
    )
    early = run_schedule("ABAB", "retained", fault="stop-after-first-miss")
    early_left = next(
        row
        for row in early["accesses"]
        if row["turn"] == 2 and row["name"] == "left-only"
    )
    correct = run_schedule("ABAB", "retained")
    correct_absent = next(
        row
        for row in correct["accesses"]
        if row["turn"] == 2 and row["name"] == "absent"
    )
    return {
        "stale_first_b_mapping": {
            "schedule": "ABAB",
            "policy": "serial",
            "turn": 2,
            "name": "shared",
            "expected_mapping_view": "B",
            "observed_mapping_view": stale_shared["mapping_view"],
            "expected_source_directory": "R",
            "observed_source_directory": stale_shared["source_directory"],
            "expected_value": "R:shared",
            "wrong_shared_value": stale_shared["value"],
            "expected_probes": ["R"],
            "observed_probes": stale_shared["directories_probed"],
            "installations": stale["installations"],
        },
        "reverse_b_precedence": {
            "schedule": "ABAB",
            "policy": "retained",
            "turn": 2,
            "name": "shared",
            "selected_mapping_view": "B",
            "expected_source_directory": "R",
            "observed_source_directory": reversed_shared["source_directory"],
            "expected_value": "R:shared",
            "wrong_shared_value": reversed_shared["value"],
            "expected_probes": ["R"],
            "observed_probes": reversed_shared["directories_probed"],
        },
        "stop_early_left_only": {
            "schedule": "ABAB",
            "policy": "retained",
            "turn": 2,
            "name": "left-only",
            "expected_value": "L:left-only",
            "observed_value": early_left["value"],
            "expected_probes": ["R", "L"],
            "observed_probes": early_left["directories_probed"],
            "genuine_absent_value": correct_absent["value"],
            "genuine_absent_probes": correct_absent["directories_probed"],
        },
    }


def render_report() -> bytes:
    """Serialize every schedule under both policies and named witnesses."""
    schedules = [
        {
            "schedule": schedule,
            "serial": run_schedule(schedule, "serial"),
            "retained": run_schedule(schedule, "retained"),
        }
        for schedule in SCHEDULES
    ]
    serial_runs = [row["serial"] for row in schedules]
    retained_runs = [row["retained"] for row in schedules]
    by_schedule = {row["schedule"]: row for row in schedules}
    abab, aabb, aaaa = by_schedule["ABAB"], by_schedule["AABB"], by_schedule["AAAA"]
    witnesses = {
        "abab_positive": {
            "schedule": "ABAB",
            "source_label": "Synthetic namespace fixture: BENIGN_PLAN9_NAMESPACE_SENTINEL",
            "serial_installations": abab["serial"]["installations"],
            "retained_installations": abab["retained"]["installations"],
            "installations_saved": abab["serial"]["installations"]
            - abab["retained"]["installations"],
        },
        "aabb_tie": {
            "schedule": "AABB",
            "source_label": "Synthetic namespace fixture: BENIGN_PLAN9_NAMESPACE_SENTINEL",
            "serial_installations": aabb["serial"]["installations"],
            "retained_installations": aabb["retained"]["installations"],
            "installations_saved": aabb["serial"]["installations"]
            - aabb["retained"]["installations"],
            "serial_peak_mappings": aabb["serial"]["peak_mappings"],
            "retained_peak_mappings": aabb["retained"]["peak_mappings"],
        },
        "always_reduces": {
            "positive_schedule": "ABAB",
            "positive_installations_saved": abab["serial"]["installations"]
            - abab["retained"]["installations"],
            "tie_schedule": "AABB",
            "tie_installations_saved": aabb["serial"]["installations"]
            - aabb["retained"]["installations"],
            "adj_supported_answer": abab["serial"]["installations"]
            > abab["retained"]["installations"],
            "semantic_truth": all(
                retained["installations"] < serial["installations"]
                for serial, retained in zip(serial_runs, retained_runs, strict=True)
            ),
        },
    }
    mixed = [row for row in schedules if len(set(row["schedule"])) == 2]
    report = {
        "format": FORMAT,
        "source_policy": "citation-only; fixed synthetic directory maps and lookup records only",
        "citation_id": "paper_plan9_from_bell_labs_1995",
        "names": list(NAMES),
        "view_order": {view: list(order) for view, order in VIEW_ORDER.items()},
        "directory_values": DIRECTORIES,
        "schedule_order": list(SCHEDULES),
        "schedules": schedules,
        "results_per_policy": sum(run["result_count"] for run in serial_runs),
        "probes_per_policy": sum(run["probe_count"] for run in serial_runs),
        "total_serial_installations": sum(run["installations"] for run in serial_runs),
        "total_retained_installations": sum(
            run["installations"] for run in retained_runs
        ),
        "mixed_schedule_count": len(mixed),
        "mixed_peak_mappings": {
            "serial": max(row["serial"]["peak_mappings"] for row in mixed),
            "retained": max(row["retained"]["peak_mappings"] for row in mixed),
        },
        "single_view_witness": {
            "schedule": "AAAA",
            "serial_installations": aaaa["serial"]["installations"],
            "retained_installations": aaaa["retained"]["installations"],
        },
        "witnesses": witnesses,
        "controls": _control_witnesses(),
        "limitations": [
            "directory contents and lookup requests are synthetic and immutable",
            "the model performs no host filesystem or namespace operation",
            "installations are logical mapping counts, not memory or latency measurements",
            "the result does not establish security isolation or kernel behavior",
        ],
    }
    return (
        json.dumps(report, ensure_ascii=False, indent=2, sort_keys=True) + "\n"
    ).encode()


def write_report() -> bool:
    """Atomically write the one fixed report and its immutable digest snapshot."""
    report = render_report()
    digest = hashlib.sha256(report).hexdigest()
    snapshot_relative = (REPORT_DIR / "snapshots" / "sha256" / digest).relative_to(
        CODE_ROOT
    )
    atomic_write_beneath(CODE_ROOT, snapshot_relative, report)
    atomic_write_beneath(CODE_ROOT, REPORT_PATH.relative_to(CODE_ROOT), report)
    return True


def check_report() -> bool:
    """Check canonical bytes and their one addressed snapshot without writing."""
    expected = render_report()
    relative = REPORT_PATH.relative_to(CODE_ROOT)
    actual = read_beneath(CODE_ROOT, relative)
    if actual != expected:
        raise ValueError(
            "Plan 9 report is stale; regenerate it with the documented command"
        )
    digest = hashlib.sha256(expected).hexdigest()
    snapshot = (REPORT_DIR / "snapshots" / "sha256" / digest).relative_to(CODE_ROOT)
    if read_beneath(CODE_ROOT, snapshot) != expected:
        raise ValueError(
            "Plan 9 report snapshot is missing or differs from canonical bytes"
        )
    return True


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    action = parser.add_mutually_exclusive_group(required=True)
    action.add_argument(
        "--write", action="store_true", help="write canonical report and snapshot"
    )
    action.add_argument(
        "--check", action="store_true", help="check report and snapshot without writes"
    )
    args = parser.parse_args(argv)
    try:
        if args.write:
            write_report()
        else:
            check_report()
    except (OSError, ValueError) as error:
        print(f"plan9-experiment: {error}", file=sys.stderr)
        return 1
    print(
        "Plan 9 experiment report is current"
        if args.check
        else "Wrote Plan 9 experiment report"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
