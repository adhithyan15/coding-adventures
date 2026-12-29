"""Run a finite synthetic comparison of Self-style slot-holder cache policies."""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
from typing import Any

from mach_experiment_io import anchor_directory, atomic_write_beneath, read_beneath

ROOT = Path(__file__).resolve().parents[2]
REPORT_DIR = ROOT / "specs/data/papers/experiments/self-1991"
POLICIES = ("uncached", "conservative", "selective")
WEIGHTS = {
    "name_probe": 10,
    "guard_check": 1,
    "cache_fill": 1,
    "generation_bump": 1,
    "edit_classification": 1,
}

# Edits happen immediately before the numbered send. Values are literal model input.
SCHEDULES: dict[str, dict[int, tuple[tuple[str, ...], ...]]] = {
    "stable": {},
    "value-edits": {
        send: (("value", "G", str(10 + send - 1)),) for send in range(2, 9)
    },
    "shadow-parent": {
        3: (("add", "P", "20"),),
        5: (("parent", "R", "G"),),
        7: (("parent", "R", "P"),),
    },
    "shadow-churn": {
        2: (("add", "P", "20"),),
        3: (("remove", "P", "x"),),
        4: (("add", "P", "20"),),
        5: (("remove", "P", "x"),),
        6: (("add", "P", "20"),),
        7: (("remove", "P", "x"),),
        8: (("add", "P", "20"),),
    },
}


def _resolve(
    parents: dict[str, str | None], slots: dict[str, dict[str, int]]
) -> tuple[str, int, int]:
    current: str | None = "R"
    probes = 0
    while current is not None:
        probes += 1
        if "x" in slots[current]:
            return current, slots[current]["x"], probes
        current = parents[current]
    raise ValueError("fixed experiment lost its x slot")


def _run(schedule: str, policy: str) -> dict[str, Any]:
    edits = SCHEDULES[schedule]
    parents: dict[str, str | None] = {"R": "P", "P": "G", "G": None}
    slots: dict[str, dict[str, int]] = {"R": {}, "P": {}, "G": {"x": 10}}
    generation = 0
    cached_holder: str | None = None
    cached_generation = -1
    name_probes = guard_checks = cache_fills = generation_bumps = 0
    cache_hits = cache_misses = 0
    edit_classifications = value_reads = 0
    resolutions: list[dict[str, Any]] = []
    applied_edits: list[dict[str, Any]] = []

    for send in range(1, 9):
        for operation in edits.get(send, ()):
            kind = operation[0]
            structurally_relevant = kind != "value"
            if kind == "value" or kind == "add":
                _, owner, raw_value = operation
                slots[owner]["x"] = int(raw_value)
                applied_edits.append(
                    {
                        "before_send": send,
                        "kind": kind,
                        "object": owner,
                        "value": int(raw_value),
                    }
                )
            elif kind == "remove":
                _, owner, _ = operation
                del slots[owner]["x"]
                applied_edits.append(
                    {"before_send": send, "kind": kind, "object": owner}
                )
            elif kind == "parent":
                _, owner, parent = operation
                parents[owner] = parent
                applied_edits.append(
                    {
                        "before_send": send,
                        "kind": kind,
                        "object": owner,
                        "parent": parent,
                    }
                )
            else:
                raise ValueError(f"unknown fixed edit kind: {kind}")

            if policy != "uncached":
                edit_classifications += 1
                if policy == "conservative" or structurally_relevant:
                    generation += 1
                    generation_bumps += 1

        holder: str
        value: int
        if policy == "uncached":
            holder, value, probes = _resolve(parents, slots)
            name_probes += probes
        else:
            guard_checks += 1
            if cached_holder is not None and cached_generation == generation:
                cache_hits += 1
                holder = cached_holder
                value = slots[holder]["x"]
            else:
                cache_misses += 1
                holder, value, probes = _resolve(parents, slots)
                name_probes += probes
                cache_fills += 1
                cached_holder = holder
                cached_generation = generation
        value_reads += 1
        resolutions.append({"send": send, "holder": holder, "value": value})

    weighted_cost = (
        name_probes * WEIGHTS["name_probe"]
        + guard_checks * WEIGHTS["guard_check"]
        + cache_fills * WEIGHTS["cache_fill"]
        + generation_bumps * WEIGHTS["generation_bump"]
        + edit_classifications * WEIGHTS["edit_classification"]
    )
    return {
        "schedule": schedule,
        "policy": policy,
        "edits": applied_edits,
        "name_probes": name_probes,
        "guard_checks": guard_checks,
        "cache_fills": cache_fills,
        "cache_hits": cache_hits,
        "cache_misses": cache_misses,
        "cache_entry_capacity": 0 if policy == "uncached" else 1,
        "generation_bumps": generation_bumps,
        "edit_classifications": edit_classifications,
        "mutation_count": len(applied_edits),
        "value_reads": value_reads,
        "weighted_cost": weighted_cost,
        "resolutions": resolutions,
    }


def build_report() -> dict[str, Any]:
    cases = [_run(schedule, policy) for schedule in SCHEDULES for policy in POLICIES]
    return {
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
            "name_probe_cost_units_per_probe": WEIGHTS["name_probe"],
            "guard_check_cost_units_per_check": WEIGHTS["guard_check"],
            "cache_fill_cost_units_per_fill": WEIGHTS["cache_fill"],
            "generation_bump_cost_units_per_bump": WEIGHTS["generation_bump"],
            "edit_classification_cost_units_per_edit": WEIGHTS["edit_classification"],
        },
        "case_count": len(cases),
        "observation_count": len(cases) * 8,
        "cases": cases,
    }


def render_report() -> bytes:
    return (
        json.dumps(build_report(), ensure_ascii=False, indent=2, sort_keys=True) + "\n"
    ).encode("utf-8")


def write_report() -> tuple[Path, Path, str]:
    data = render_report()
    digest = hashlib.sha256(data).hexdigest()
    root, relative = anchor_directory(ROOT, REPORT_DIR)
    atomic_write_beneath(root, relative / "report.json", data)
    atomic_write_beneath(root, relative / "snapshots/sha256" / digest, data)
    return REPORT_DIR / "report.json", REPORT_DIR / "snapshots/sha256" / digest, digest


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--check", action="store_true", help="check generated report and snapshot bytes"
    )
    args = parser.parse_args()
    data = render_report()
    digest = hashlib.sha256(data).hexdigest()
    paths = (
        (REPORT_DIR / "report.json", data),
        (REPORT_DIR / "snapshots/sha256" / digest, data),
    )
    try:
        if args.check:
            for path, expected in paths:
                if read_beneath(ROOT, path.relative_to(ROOT)) != expected:
                    parser.exit(1, f"Self experiment output is stale: {path.name}\n")
        else:
            write_report()
    except (OSError, ValueError) as error:
        parser.exit(1, f"Cannot process Self experiment output: {error}\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
