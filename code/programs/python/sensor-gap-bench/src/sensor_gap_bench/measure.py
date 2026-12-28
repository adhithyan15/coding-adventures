"""Collect bounded paired timing observations through an explicit clock."""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass
from math import isfinite

from microbenchmark import Config, collect
from rank_statistics import median

type Vector = tuple[float, ...]

_PAIR_COUNT = 40
_P95_INDEX = 37
_ORDER_SEED = 23807
# One existing 36-step gap with at most eight projected features per step.
_MAX_VECTOR = 36 * 8


@dataclass(frozen=True, slots=True)
class GapLane:
    """Invoke one fixed workload and check its own frozen output."""

    invoke: Callable[[], Vector]
    expected: Vector


def _is_finite_vector(vector: object) -> bool:
    return (
        type(vector) is tuple
        and 1 <= len(vector) <= _MAX_VECTOR
        and all(
            type(value) is int
            and -(2**63) <= value < 2**63
            or type(value) is float
            and isfinite(value)
            for value in vector
        )
    )


def _checked(lane: GapLane) -> Callable[[int], int]:
    if not _is_finite_vector(lane.expected):
        raise ValueError("invalid frozen lane output")

    def run(batch_size: int) -> int:
        if batch_size != 1:
            raise ValueError("measurement requires one whole gap")
        observed = lane.invoke()
        if not _is_finite_vector(observed) or observed != lane.expected:
            raise ValueError("measured lane output drift")
        return 1

    return run


def _summary(samples: list[int]) -> dict[str, int | float]:
    ordered = sorted(samples)
    return {"p50_ns": median(ordered), "p95_ns": ordered[_P95_INDEX]}


def paired_gap_latency(
    baseline: GapLane, candidate: GapLane, *, clock: Callable[[], int]
) -> dict:
    """Summarize 40 paired observations including exact output checking."""
    report = collect(
        _checked(baseline),
        _checked(candidate),
        expected_checksum=1,
        config=Config(pairs=_PAIR_COUNT, seed=_ORDER_SEED, max_batch=1, target_ns=1),
        clock=clock,
    )
    return {
        "pairs": len(report.pairs),
        "batch_size": report.batch_size,
        "order_seed": _ORDER_SEED,
        "work_unit": "whole-gap",
        "includes_output_check": True,
        "baseline": _summary([pair.baseline_ns for pair in report.pairs]),
        "candidate": _summary([pair.candidate_ns for pair in report.pairs]),
        "pair_order": [pair.order for pair in report.pairs],
    }
