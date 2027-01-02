#!/usr/bin/env python3
"""Discharge the boundary and depth ring induction obligations in Z3."""

import argparse
import json
import subprocess
import time
from pathlib import Path


DECLARATIONS = """
(set-logic QF_AUFLIA)
(declare-const module_size Int)
(declare-const instruction_index Int)
(declare-const next_index Int)
(declare-const previous_next_index Int)
(declare-const later_next_index Int)
(declare-const target Int)
(declare-const other_target Int)
(declare-const position Int)
(declare-const old_position Int)
(declare-const value Int)
(declare-const compact (Array Int Int))
(declare-const reference (Array Int Int))

(define-fun slot ((index Int)) Int (mod index RING_WIDTH))
(define-fun in_module ((index Int)) Bool
  (and (<= 0 index) (< index module_size)))
(define-fun in_jump_range ((index Int) (after_jump Int)) Bool
  (and (<= (- after_jump 128) index) (<= index (+ after_jump 127))))

(assert (and (<= 0 module_size) (<= module_size 8192)))
"""

# Prove each step for an arbitrary other cell. A store at the same logical
# position changes both arrays; a store elsewhere must leave the cell alone.
STORE_PRESERVES_CELL = """
(= (select (store compact (slot position) value) (slot old_position))
   (select (store reference position value) old_position))
"""
CELL_AGREES = "(= (select compact (slot old_position)) (select reference old_position))"

OBLIGATIONS = {
    "boundary_scan_cannot_overwrite_a_future_query": (
        [
            "(in_module position)",
            "(in_module target)",
            "(in_jump_range position next_index)",
            "(in_jump_range target later_next_index)",
            "(<= next_index later_next_index)",
            "(< target position)",
        ],
        "(not (= (slot position) (slot target)))",
    ),
    "boundary_read_in_lookup_span_has_unique_slot": (
        [
            "(in_module position)",
            "(in_module target)",
            "(in_jump_range target next_index)",
            "(<= previous_next_index next_index)",
            "(<= position (+ previous_next_index 127))",
            "(< target position)",
        ],
        "(not (= (slot position) (slot target)))",
    ),
    "depth_arrival_preserves_other_live_cells": (
        [
            "(in_module position)",
            "(in_module old_position)",
            "(= position instruction_index)",
            "(<= (- instruction_index 127) old_position)",
            "(<= old_position (+ instruction_index 127))",
            CELL_AGREES,
        ],
        STORE_PRESERVES_CELL,
    ),
    "depth_forward_store_preserves_other_live_cells": (
        [
            "(in_module position)",
            "(in_module old_position)",
            "(< instruction_index next_index)",
            "(< instruction_index position)",
            "(in_jump_range position next_index)",
            "(<= (- next_index 127) old_position)",
            "(<= old_position (+ next_index 127))",
            CELL_AGREES,
        ],
        STORE_PRESERVES_CELL,
    ),
    "depth_backward_read_is_within_the_recorded_window": (
        [
            "(in_module target)",
            "(in_module instruction_index)",
            "(< instruction_index next_index)",
            "(<= target instruction_index)",
            "(in_jump_range target next_index)",
        ],
        "(<= (- instruction_index 127) target)",
    ),
    "depth_pending_targets_cannot_alias": (
        [
            "(in_module target)",
            "(in_module other_target)",
            "(= next_index (+ instruction_index 2))",
            "(< instruction_index target)",
            "(< instruction_index other_target)",
            "(< instruction_index next_index)",
            "(<= other_target (+ instruction_index 127))",
            "(in_jump_range target next_index)",
            "(not (= target other_target))",
        ],
        "(not (= (slot target) (slot other_target)))",
    ),
}

# For a scan between lookups, all writes up to the current target matter,
# including positions far behind it. Only a write after the future queried
# position can replace its saved bit. For such writes the lower range bound
# follows from target >= later_next_index - 128 and next_index <= later_next_index.


def check(
    solver: str, assumptions: list[str], conclusion: str, ring_width: int = 256,
) -> tuple[str, float]:
    assertions = "".join(f"(assert {assumption})\n" for assumption in assumptions)
    # Check that the implication's premises describe a feasible state.
    query = (
        DECLARATIONS.replace("RING_WIDTH", str(ring_width)) + assertions + "(check-sat)\n(push)\n"
        f"(assert (not {conclusion}))\n(check-sat)\n"
    )
    start = time.monotonic()
    result = subprocess.run(
        [solver, "-in", "-smt2"], input=query, text=True,
        capture_output=True, timeout=10, check=True,
    )
    feasible, counterexample = result.stdout.split()
    if feasible != "sat":
        raise RuntimeError(f"induction premises are {feasible}")
    return counterexample, time.monotonic() - start


def main() -> None:
    options = argparse.ArgumentParser(description=__doc__)
    options.add_argument("receipt", type=Path)
    options.add_argument("--z3", default="z3")
    args = options.parse_args()
    results = {}
    for name, (assumptions, conclusion) in OBLIGATIONS.items():
        result, elapsed = check(args.z3, assumptions, conclusion)
        results[name] = {"negated_property": result, "seconds": elapsed}
        if result != "unsat":
            raise SystemExit(f"{name}: {result}")
    assumptions, conclusion = OBLIGATIONS["boundary_scan_cannot_overwrite_a_future_query"]
    mutation, elapsed = check(args.z3, assumptions, conclusion, ring_width=255)
    if mutation != "sat":
        raise SystemExit(f"255-slot mutation: {mutation}")
    args.receipt.write_text(json.dumps({
        "solver": subprocess.check_output([args.z3, "--version"], text=True).strip(),
        "module_limit_bytes": 8192,
        "proof": "inductive ring liveness and pointwise array agreement",
        "obligations": results,
        "mutation": {
            "ring_width": 255, "negated_property": mutation, "seconds": elapsed,
            "example": {"position": 255, "target": 0, "next_index": 128, "later_next_index": 128},
        },
    }, indent=2) + "\n")


if __name__ == "__main__":
    main()
