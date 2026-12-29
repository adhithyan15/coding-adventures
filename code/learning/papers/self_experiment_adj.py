"""Render byte-pinned Adj evidence for the synthetic Self cache experiment."""

from __future__ import annotations

import argparse
import hashlib
import json
from typing import Any

from mach_experiment_io import atomic_write_beneath, read_beneath
from self_1991_slot_cache_experiment import REPORT_DIR, ROOT, render_report

NAMES = ("self-1991.dictionary.adj", "self-1991.rulebook.adj", "self-1991.query.adj")
POLICIES = ("uncached", "conservative", "selective")
SCHEDULES = ("stable", "value-edits", "shadow-parent", "shadow-churn")
PROBES = {
    "stable": {"uncached": 24, "conservative": 3, "selective": 3},
    "value-edits": {"uncached": 24, "conservative": 24, "selective": 3},
    "shadow-parent": {"uncached": 18, "conservative": 9, "selective": 9},
    "shadow-churn": {"uncached": 20, "conservative": 20, "selective": 20},
}


def _expected_case(schedule: str, policy: str) -> dict[str, Any]:
    edit_rows = {
        "stable": [],
        "value-edits": [
            {"before_send": send, "kind": "value", "object": "G", "value": 9 + send}
            for send in range(2, 9)
        ],
        "shadow-parent": [
            {"before_send": 3, "kind": "add", "object": "P", "value": 20},
            {"before_send": 5, "kind": "parent", "object": "R", "parent": "G"},
            {"before_send": 7, "kind": "parent", "object": "R", "parent": "P"},
        ],
        "shadow-churn": [
            {"before_send": 2, "kind": "add", "object": "P", "value": 20},
            {"before_send": 3, "kind": "remove", "object": "P"},
            {"before_send": 4, "kind": "add", "object": "P", "value": 20},
            {"before_send": 5, "kind": "remove", "object": "P"},
            {"before_send": 6, "kind": "add", "object": "P", "value": 20},
            {"before_send": 7, "kind": "remove", "object": "P"},
            {"before_send": 8, "kind": "add", "object": "P", "value": 20},
        ],
    }
    if schedule == "stable":
        resolutions = [{"send": i, "holder": "G", "value": 10} for i in range(1, 9)]
    elif schedule == "value-edits":
        resolutions = [{"send": i, "holder": "G", "value": 9 + i} for i in range(1, 9)]
    elif schedule == "shadow-parent":
        holders = [("G", 10)] * 2 + [("P", 20)] * 2 + [("G", 10)] * 2 + [("P", 20)] * 2
        resolutions = [
            {"send": i, "holder": holder, "value": value}
            for i, (holder, value) in enumerate(holders, 1)
        ]
    else:
        holders = [("G", 10), ("P", 20)] * 4
        resolutions = [
            {"send": i, "holder": holder, "value": value}
            for i, (holder, value) in enumerate(holders, 1)
        ]

    probes = PROBES[schedule][policy]
    if policy == "uncached":
        guards, fills, bumps, classifications = 0, 0, 0, 0
        hits, misses = 0, 0
    else:
        guards = 8
        fills = {
            "stable": {"conservative": 1, "selective": 1},
            "value-edits": {"conservative": 8, "selective": 1},
            "shadow-parent": {"conservative": 4, "selective": 4},
            "shadow-churn": {"conservative": 8, "selective": 8},
        }[schedule][policy]
        bumps = {
            "stable": {"conservative": 0, "selective": 0},
            "value-edits": {"conservative": 7, "selective": 0},
            "shadow-parent": {"conservative": 3, "selective": 3},
            "shadow-churn": {"conservative": 7, "selective": 7},
        }[schedule][policy]
        classifications = {
            "stable": 0,
            "value-edits": 7,
            "shadow-parent": 3,
            "shadow-churn": 7,
        }[schedule]
        misses = fills
        hits = 8 - misses
    cost = probes * 10 + guards + fills + bumps + classifications
    return {
        "schedule": schedule,
        "policy": policy,
        "edits": edit_rows[schedule],
        "name_probes": probes,
        "guard_checks": guards,
        "cache_fills": fills,
        "cache_hits": hits,
        "cache_misses": misses,
        "cache_entry_capacity": 0 if policy == "uncached" else 1,
        "generation_bumps": bumps,
        "edit_classifications": classifications,
        "mutation_count": len(edit_rows[schedule]),
        "value_reads": 8,
        "weighted_cost": cost,
        "resolutions": resolutions,
    }


def _exact(actual: object, expected: object, label: str) -> None:
    if type(actual) is not type(expected):
        raise ValueError(f"{label} has the wrong JSON type")
    if isinstance(expected, dict):
        if actual.keys() != expected.keys():
            raise ValueError(f"{label} has unexpected or missing fields")
        for key, value in expected.items():
            _exact(actual[key], value, f"{label}.{key}")
    elif isinstance(expected, list):
        if len(actual) != len(expected):
            raise ValueError(f"{label} has the wrong length")
        for index, value in enumerate(expected):
            _exact(actual[index], value, f"{label}[{index}]")
    elif actual != expected:
        raise ValueError(f"{label} differs from the independent expectation")


def _unique_object(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    result: dict[str, Any] = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON key: {key}")
        result[key] = value
    return result


def _case_bytes(report: bytes, row: dict[str, Any]) -> str:
    canonical = json.dumps(row, ensure_ascii=False, indent=2, sort_keys=True)
    encoded = "\n".join("    " + line for line in canonical.splitlines()).encode(
        "utf-8"
    )
    offset = report.find(encoded)
    if offset < 0:
        raise ValueError("expected complete case row is not present in report bytes")
    return f'quote "{_adj_string(encoded.decode("utf-8"))}" at {offset} snapshot "{hashlib.sha256(report).hexdigest()}"'


def _adj_string(value: str) -> str:
    return (
        value.replace("\\", "\\\\")
        .replace('"', '\\"')
        .replace("\n", "\\n")
        .replace("\t", "\\t")
    )


def render_from(report: bytes) -> tuple[str, str, str]:
    try:
        document = json.loads(report.decode("utf-8"), object_pairs_hook=_unique_object)
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise ValueError(f"invalid experiment report JSON: {error}") from error
    expected_cases = [
        _expected_case(schedule, policy)
        for schedule in SCHEDULES
        for policy in POLICIES
    ]
    if (
        not isinstance(document, dict)
        or document.get("format") != "self-slot-holder-cache-experiment/v1"
    ):
        raise ValueError("unexpected Self experiment report format")
    expected_document = {
        "format": "self-slot-holder-cache-experiment/v1",
        "evidence_kind": "original synthetic model output",
        "citation_id": "paper_self_1987",
        "semantics_basis": "1991 revision; not the 1987 original",
        "objects": ["R", "P", "G"],
        "initial_parent_chain": ["R", "P", "G"],
        "selector": "x",
        "initial_slot": {"holder": "G", "value": 10},
        "sends_per_schedule": 8,
        "cache_key": ["receiver", "selector", "global_generation"],
        "cache_entry": "holder identity; read the current value on each hit",
        "cost_weights": {
            "name_probe_cost_units_per_probe": 10,
            "guard_check_cost_units_per_check": 1,
            "cache_fill_cost_units_per_fill": 1,
            "generation_bump_cost_units_per_bump": 1,
            "edit_classification_cost_units_per_edit": 1,
        },
        "case_count": 12,
        "observation_count": 96,
        "cases": expected_cases,
    }
    _exact(document, expected_document, "report")
    canonical_report = (
        json.dumps(document, ensure_ascii=False, indent=2, sort_keys=True) + "\n"
    ).encode("utf-8")
    if report != canonical_report:
        raise ValueError("experiment report is not canonical JSON")

    rows = {(row["schedule"], row["policy"]): row for row in expected_cases}
    value_conservative = rows[("value-edits", "conservative")]
    value_selective = rows[("value-edits", "selective")]
    churn_uncached = rows[("shadow-churn", "uncached")]
    churn_conservative = rows[("shadow-churn", "conservative")]
    churn_selective = rows[("shadow-churn", "selective")]
    digest = hashlib.sha256(report).hexdigest()
    value_cons_quote = _case_bytes(report, value_conservative)
    value_sel_quote = _case_bytes(report, value_selective)
    churn_uncached_quote = _case_bytes(report, churn_uncached)
    churn_cons_quote = _case_bytes(report, churn_conservative)
    churn_selective_quote = _case_bytes(report, churn_selective)
    source = f"Synthetic Self slot-cache report sha256:{digest}"

    dictionary = "\n".join(
        [
            f"% Generated from synthetic report bytes sha256:{digest}; source paper text is not evidence.",
            "% Model semantics follow the distinct 1991 revision; historical paper metadata is citation-only.",
            "dictionary self_slot_vocab {",
            "    define conservative_value_probes : finding",
            "    define selective_value_probes : finding",
            "    define churn_uncached_probes : finding",
            "    define churn_conservative_probes : finding",
            "    define churn_selective_probes : finding",
            "    define value_edit_probe_savings : finding",
            "    define churn_probe_savings : finding",
            "    define value_edit_selective_saves_probes : hypothesis",
            "    define selective_cache_always_saves : hypothesis",
            "    define shadow_churn_saves_zero : hypothesis",
            "}",
            "",
        ]
    )
    rulebook = "\n".join(
        [
            "% The universal conclusion intentionally extrapolates one stable-holder result.",
            "% Model semantics follow the distinct 1991 revision; evidence below is synthetic.",
            'import "self-1991.dictionary.adj"',
            "formulabook self_slot_formula {",
            "    formula value_edit_probe_savings(conservative_value_probes, selective_value_probes) = conservative_value_probes - selective_value_probes",
            f'        source "{source}" trust empirical',
            f"        {value_cons_quote}",
            "    formula churn_probe_savings(churn_conservative_probes, churn_selective_probes) = churn_conservative_probes - churn_selective_probes",
            f'        source "{source}" trust empirical',
            f"        {churn_cons_quote}",
            "}",
            "rulebook self_slot_claims {",
            "    use self_slot_vocab",
            "    prior 0.5 for value_edit_selective_saves_probes",
            f'        source "{source}" trust empirical',
            f"        {value_cons_quote}",
            "    contributes 1000000 from value_edit_probe_savings(conservative_value_probes, selective_value_probes) == 21 to value_edit_selective_saves_probes",
            f'        source "{source}" trust empirical',
            f"        {value_sel_quote}",
            "    prior 0.5 for selective_cache_always_saves",
            f'        source "{source}" trust empirical',
            f"        {value_sel_quote}",
            "    contributes 1000000 from value_edit_probe_savings(conservative_value_probes, selective_value_probes) == 21 to selective_cache_always_saves",
            f'        source "{source}" trust empirical',
            f"        {value_sel_quote}",
            "    prior 0.5 for shadow_churn_saves_zero",
            f'        source "{source}" trust empirical',
            f"        {churn_cons_quote}",
            "    contributes 1000000 from churn_probe_savings(churn_conservative_probes, churn_selective_probes) == 0 to shadow_churn_saves_zero",
            f'        source "{source}" trust empirical',
            f"        {churn_selective_quote}",
            "}",
            "",
        ]
    )
    query = "\n".join(
        [
            "% Replay of the selected value-edit claim is separate from the churn counterexample.",
            "% This model uses 1991 revision semantics; the cited paper metadata is not evidence.",
            'import "self-1991.rulebook.adj"',
            "use self_slot_vocab",
            "observe conservative_value_probes(24)",
            f'    source "{source}" trust empirical',
            f"    {value_cons_quote}",
            "observe selective_value_probes(3)",
            f'    source "{source}" trust empirical',
            f"    {value_sel_quote}",
            "observe churn_uncached_probes(20)",
            f'    source "{source}" trust empirical',
            f"    {churn_uncached_quote}",
            "observe churn_conservative_probes(20)",
            f'    source "{source}" trust empirical',
            f"    {churn_cons_quote}",
            "observe churn_selective_probes(20)",
            f'    source "{source}" trust empirical',
            f"    {churn_selective_quote}",
            "? value_edit_selective_saves_probes",
            "? selective_cache_always_saves",
            "? shadow_churn_saves_zero",
            "",
        ]
    )
    return dictionary, rulebook, query


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--check",
        action="store_true",
        help="check generated Adj inputs and report snapshot",
    )
    args = parser.parse_args()
    report = render_report()
    outputs = render_from(report)
    digest = hashlib.sha256(report).hexdigest()
    expected = [
        (REPORT_DIR / "report.json", report),
        (REPORT_DIR / "snapshots/sha256" / digest, report),
    ]
    expected.extend(
        (REPORT_DIR / name, content.encode("utf-8"))
        for name, content in zip(NAMES, outputs)
    )
    try:
        if args.check:
            for path, content in expected:
                if read_beneath(ROOT, path.relative_to(ROOT)) != content:
                    parser.exit(1, f"Self generated output is stale: {path.name}\n")
        else:
            for path, content in expected:
                atomic_write_beneath(ROOT, path.relative_to(ROOT), content)
    except (OSError, ValueError) as error:
        parser.exit(1, f"Cannot process Self generated output: {error}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
