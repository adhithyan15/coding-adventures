"""Pure paired diagnostics for the fixed sensor-gap development schedule."""

from __future__ import annotations

import math
from dataclasses import dataclass
from itertools import chain
from typing import Literal

__all__ = [
    "DevelopmentDiagnostic",
    "DevelopmentError",
    "HorizonDiagnostic",
    "PairedMetrics",
    "diagnose_development",
]

_SERIES = "uci374-indoor-v1"
_SEEDS = (7, 17, 27)
_GAP_SHAPE = ((36, 3), (84, 12), (144, 36))
_DEVELOPMENT_BLOCKS = (("train", (0, 1776, 3552)), ("validation", (5184, 5808, 6432)))
_SCHEDULE = tuple(
    (
        role,
        horizon,
        tuple((block + gap, offset) for block in blocks for offset in range(horizon)),
    )
    for role, blocks in _DEVELOPMENT_BLOCKS
    for gap, horizon in _GAP_SHAPE
)
_GAP_LENGTHS = {
    (role, block + gap): horizon
    for role, blocks in _DEVELOPMENT_BLOCKS
    for block in blocks
    for gap, horizon in _GAP_SHAPE
}
_MAX_ROWS = len(_SEEDS) * sum(len(keys) for _, _, keys in _SCHEDULE)
_MAX_ABSOLUTE_ERROR_C = 1_000.0
_RecordID = tuple[str, int, int, int]
_Pair = tuple[float, float]


@dataclass(frozen=True, slots=True)
class DevelopmentError:
    """One admitted signed prediction-minus-target error on a development key."""

    role: str
    seed: int
    key: tuple[str, int, int]
    error_c: float


@dataclass(frozen=True, slots=True)
class PairedMetrics:
    """Descriptive errors pooled equally over fully paired fixed seeds."""

    candidate_bias_c: float
    simple_bias_c: float
    candidate_mae_c: float
    simple_mae_c: float
    candidate_p95_c: float
    simple_p95_c: float
    absolute_error_excess_c: float


@dataclass(frozen=True, slots=True)
class HorizonDiagnostic:
    """Expected and observed coverage for one development role and horizon."""

    role: str
    horizon_steps: int
    expected_per_seed: int
    paired_counts: tuple[tuple[int, int], ...]
    metrics: PairedMetrics | None


@dataclass(frozen=True, slots=True)
class DevelopmentDiagnostic:
    """Coverage, paired diagnostics and any eligible development horizon."""

    simple_family: str
    simple_arm: str | None
    failed_seeds: tuple[int, ...]
    horizons: tuple[HorizonDiagnostic, ...]
    validation_ranking: tuple[int, ...]
    selected_horizon: int | None
    ineligible_reason: (
        Literal["failed-seed", "missing-keys", "nonpositive-excess"] | None
    )


def _index_errors(
    rows: tuple[DevelopmentError, ...], failed_seeds: tuple[int, ...] = ()
) -> dict[_RecordID, float]:
    if type(rows) is not tuple or len(rows) > _MAX_ROWS:
        raise ValueError("development errors must be a tuple of at most 918 records")
    indexed: dict[_RecordID, float] = {}
    previous: _RecordID | None = None
    for row in rows:
        if (
            type(row) is not DevelopmentError
            or type(row.role) is not str
            or type(row.seed) is not int
            or row.seed not in _SEEDS
            or row.seed in failed_seeds
            or type(row.key) is not tuple
            or len(row.key) != 3
        ):
            raise ValueError("invalid development role, seed or key")
        series, start, offset = row.key
        if (
            type(series) is not str
            or series != _SERIES
            or type(start) is not int
            or type(offset) is not int
            or not 0 <= offset < _GAP_LENGTHS.get((row.role, start), 0)
        ):
            raise ValueError("record is outside the fixed development schedule")
        identity = (row.role, row.seed, start, offset)
        if previous is not None and identity <= previous:
            raise ValueError("development keys must be unique and in canonical order")
        if (
            type(row.error_c) not in (float, int)
            or not -_MAX_ABSOLUTE_ERROR_C <= row.error_c <= _MAX_ABSOLUTE_ERROR_C
        ):
            raise ValueError("signed development error is outside the finite bound")
        indexed[identity] = float(row.error_c)
        previous = identity
    return indexed


def _check_shared_rule(indexed: dict[_RecordID, float]) -> None:
    """A rule's signed error at one key must not depend on candidate seed."""
    shared: dict[tuple[str, int, int], float] = {}
    for (role, _, start, offset), error in indexed.items():
        if shared.setdefault((role, start, offset), error) != error:
            raise ValueError("shared simple rule has inconsistent seed errors")


def _metrics(pairs: tuple[_Pair, ...]) -> PairedMetrics:
    candidate, simple = zip(*pairs, strict=True)
    candidate_absolute = tuple(map(abs, candidate))
    simple_absolute = tuple(map(abs, simple))
    count = len(pairs)
    rank = (19 * count + 19) // 20 - 1
    # Accumulate both sides together so canceling large terms preserve
    # residuals that a separate subtraction for each pair would round away.
    excess = math.fsum(
        chain(candidate_absolute, (-error for error in simple_absolute))
    ) / count
    return PairedMetrics(
        math.fsum(candidate) / count,
        math.fsum(simple) / count,
        math.fsum(candidate_absolute) / count,
        math.fsum(simple_absolute) / count,
        sorted(candidate_absolute)[rank],
        sorted(simple_absolute)[rank],
        excess,
    )


def _horizon(
    role: str,
    steps: int,
    keys: tuple[tuple[int, int], ...],
    candidate: dict[_RecordID, float],
    simple: dict[_RecordID, float],
) -> HorizonDiagnostic:
    # Index independently before forming the intersection. Missing evidence
    # changes coverage, never the denominator of a reported family metric.
    paired_by_seed = tuple(
        tuple(
            (candidate[key], simple[key])
            for start, offset in keys
            if (key := (role, seed, start, offset)) in candidate and key in simple
        )
        for seed in _SEEDS
    )
    expected = len(keys)
    counts = tuple(len(pairs) for pairs in paired_by_seed)
    metrics = (
        _metrics(tuple(pair for pairs in paired_by_seed for pair in pairs))
        if all(count == expected for count in counts)
        else None
    )
    return HorizonDiagnostic(
        role, steps, expected, tuple(zip(_SEEDS, counts, strict=True)), metrics
    )


def diagnose_development(
    candidate: tuple[DevelopmentError, ...],
    simple: tuple[DevelopmentError, ...],
    *,
    simple_family: str,
    simple_arm: str | None = None,
    failed_seeds: tuple[int, ...] = (),
) -> DevelopmentDiagnostic:
    """Summarize admitted errors without loading data or running predictions."""
    if type(simple_family) is not str or simple_family not in (
        "carry-forward",
        "neighbor-change",
        "linear",
    ):
        raise ValueError("unsupported locked simple method")
    if simple_family == "linear":
        if type(simple_arm) is not str or simple_arm not in (
            "real",
            "synthetic",
            "mixed",
        ):
            raise ValueError("linear requires its admitted locked arm")
    elif simple_arm is not None:
        raise ValueError("shared simple rule has no arm")
    if (
        type(failed_seeds) is not tuple
        or len(failed_seeds) > len(_SEEDS)
        or any(type(seed) is not int or seed not in _SEEDS for seed in failed_seeds)
        or failed_seeds != tuple(sorted(set(failed_seeds)))
    ):
        raise ValueError("failed seeds must be distinct fixed seeds in ascending order")

    candidate_index = _index_errors(candidate, failed_seeds)
    simple_index = _index_errors(simple)
    if simple_family != "linear":
        _check_shared_rule(simple_index)
    horizons = tuple(
        _horizon(role, steps, keys, candidate_index, simple_index)
        for role, steps, keys in _SCHEDULE
    )
    ranked = sorted(
        (-row.metrics.absolute_error_excess_c, row.horizon_steps)
        for row in horizons
        if row.role == "validation" and row.metrics is not None
    )
    reason: Literal["failed-seed", "missing-keys", "nonpositive-excess"] | None
    if failed_seeds:
        reason = "failed-seed"
    elif any(row.metrics is None for row in horizons):
        reason = "missing-keys"
    elif ranked[0][0] >= 0:
        reason = "nonpositive-excess"
    else:
        reason = None
    return DevelopmentDiagnostic(
        simple_family,
        simple_arm,
        failed_seeds,
        horizons,
        tuple(steps for _, steps in ranked),
        ranked[0][1] if reason is None else None,
        reason,
    )
