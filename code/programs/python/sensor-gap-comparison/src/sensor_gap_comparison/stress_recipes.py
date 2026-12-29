"""Produce bounded paired synthetic recipes from consistent development evidence."""

from __future__ import annotations

import hashlib
import json
import math
from dataclasses import dataclass

from sensor_gap_task import DropoutEvent, GeneratorConfig, HeatPulse, generate_fixture

from sensor_gap_comparison.cases import (
    _GAP_SHAPE,
    _MAX_ABSOLUTE_ERROR_C,
    _SCHEDULE,
    _SEEDS,
    DevelopmentDiagnostic,
    HorizonDiagnostic,
    PairedMetrics,
)
from sensor_gap_comparison.replay_inputs import ReplayLock, _lock_record

__all__ = ["PairedStressRecipe", "produce_paired_stress_recipe"]

_RECIPE_REVISION = 1
_GENERATOR_VERSION = 1
_ROWS_PER_SERIES = 192
_NOISE_MILLICELSIUS = 30
_MAX_RECIPE_BYTES = 16_384
_PULSE_ROOM = 4
_PULSE_MAGNITUDE = 1000
_DROPOUTS = (DropoutEvent("T4", 82, 2), DropoutEvent("RH_4", 82, 2))
_ROUNDING_TOLERANCE_C = 1e-12
_START_BY_HORIZON = {length: start for start, length in _GAP_SHAPE}
_Group = tuple[str, str, int, tuple[int, ...], tuple[int, ...]]
_GROUPS: tuple[_Group, ...] = (
    (
        "train-4101",
        "train",
        4101,
        (-800, -550, -300, -50, 200, 450, 700, 950, 1200),
        (1200, 1050, 900, 750, 600, 450, 300, 150, 0),
    ),
    (
        "validation-4102",
        "validation",
        4102,
        (900, 700, 500, 300, 100, -100, -300, -500, -700),
        (-1300, -1100, -900, -700, -500, -300, -100, 100, 300),
    ),
    (
        "validation-4103",
        "validation",
        4103,
        (350, -650, 1000, -150, 700, -950, 150, 1150, -400),
        (500, -950, 1300, -450, 1700, -1250, 150, -1550, 850),
    ),
)


@dataclass(frozen=True, slots=True)
class PairedStressRecipe:
    """Canonical recipe bytes and their SHA-256 digest, with no observations."""

    canonical_json: bytes
    sha256: str


def _bounded(value: object, lowest: float) -> bool:
    return (type(value) is int or type(value) is float) and (
        lowest <= value <= _MAX_ABSOLUTE_ERROR_C
    )


def _check_metrics(
    metrics: PairedMetrics, candidate_count: int, simple_count: int
) -> None:
    if not all(
        _bounded(value, -_MAX_ABSOLUTE_ERROR_C)
        for value in (
            metrics.candidate_bias_c,
            metrics.simple_bias_c,
            metrics.absolute_error_excess_c,
        )
    ) or not all(
        _bounded(value, 0)
        for value in (
            metrics.candidate_mae_c,
            metrics.simple_mae_c,
            metrics.candidate_p95_c,
            metrics.simple_p95_c,
        )
    ):
        raise ValueError("invalid development metric")
    if (
        abs(metrics.candidate_bias_c) > metrics.candidate_mae_c + _ROUNDING_TOLERANCE_C
        or abs(metrics.simple_bias_c) > metrics.simple_mae_c + _ROUNDING_TOLERANCE_C
        or not math.isclose(
            metrics.absolute_error_excess_c,
            metrics.candidate_mae_c - metrics.simple_mae_c,
            rel_tol=0,
            abs_tol=_ROUNDING_TOLERANCE_C,
        )
    ):
        raise ValueError("development bias or paired error excess is inconsistent")
    candidate_rank = (19 * candidate_count + 19) // 20
    simple_rank = (19 * simple_count + 19) // 20
    candidate_tail_fraction = (candidate_count - candidate_rank + 1) / candidate_count
    simple_tail_fraction = (simple_count - simple_rank + 1) / simple_count
    if (
        metrics.candidate_mae_c + _ROUNDING_TOLERANCE_C
        < metrics.candidate_p95_c * candidate_tail_fraction
        or metrics.simple_mae_c + _ROUNDING_TOLERANCE_C
        < metrics.simple_p95_c * simple_tail_fraction
    ):
        raise ValueError("development nearest-rank p95 is inconsistent with MAE")
    if (
        metrics.candidate_mae_c
        > (
            candidate_rank * metrics.candidate_p95_c
            + (candidate_count - candidate_rank) * _MAX_ABSOLUTE_ERROR_C
        )
        / candidate_count
        + _ROUNDING_TOLERANCE_C
        or metrics.simple_mae_c
        > (
            simple_rank * metrics.simple_p95_c
            + (simple_count - simple_rank) * _MAX_ABSOLUTE_ERROR_C
        )
        / simple_count
        + _ROUNDING_TOLERANCE_C
    ):
        raise ValueError("development nearest-rank p95 is inconsistent with MAE")

    # If at least two errors are at or above p95, the MAE lower bound already
    # covers this inequality. Only the three-step shared rule has one such
    # required error. Its magnitude can be canceled by at most the rest of
    # the total absolute error.
    if (
        simple_rank == simple_count
        and abs(metrics.simple_bias_c) + metrics.simple_mae_c + _ROUNDING_TOLERANCE_C
        < 2 * metrics.simple_p95_c / simple_count
    ):
        raise ValueError("signed bias is inconsistent with nearest-rank p95")


def _covered_metrics(
    row: HorizonDiagnostic,
    role: str,
    horizon: int,
    expected: int,
    failed: tuple[int, ...],
    *,
    shared_simple: bool,
) -> PairedMetrics | None:
    if (
        type(row) is not HorizonDiagnostic
        or type(row.role) is not str
        or row.role != role
        or type(row.horizon_steps) is not int
        or row.horizon_steps != horizon
        or type(row.expected_per_seed) is not int
        or row.expected_per_seed != expected
        or type(row.paired_counts) is not tuple
        or len(row.paired_counts) != len(_SEEDS)
    ):
        raise ValueError("invalid development role, horizon or coverage shape")
    counts = []
    for pair, seed in zip(row.paired_counts, _SEEDS, strict=True):
        if (
            type(pair) is not tuple
            or len(pair) != 2
            or type(pair[0]) is not int
            or pair[0] != seed
            or type(pair[1]) is not int
            or not 0 <= pair[1] <= expected
            or (seed in failed and pair[1] != 0)
        ):
            raise ValueError("invalid development seed coverage")
        counts.append(pair[1])
    if any(count != expected for count in counts):
        if row.metrics is not None:
            raise ValueError("partial development coverage cannot carry family metrics")
        return None
    if type(row.metrics) is not PairedMetrics:
        raise ValueError("complete development coverage must carry family metrics")
    candidate_count = expected * len(_SEEDS)
    # A shared rule contributes the same error for each key across all seeds.
    # Equal replication preserves its mean and nearest-rank percentile.
    simple_count = expected if shared_simple else candidate_count
    _check_metrics(row.metrics, candidate_count, simple_count)
    return row.metrics


def _selection(diagnostic: DevelopmentDiagnostic) -> tuple[int, int] | None:
    if type(diagnostic) is not DevelopmentDiagnostic:
        raise ValueError("expected bounded development diagnostic")
    simple_family, _ = _lock_record(
        ReplayLock(diagnostic.simple_family, diagnostic.simple_arm)
    )
    failed = diagnostic.failed_seeds
    if (
        type(failed) is not tuple
        or len(failed) > len(_SEEDS)
        or any(type(seed) is not int or seed not in _SEEDS for seed in failed)
        or failed != tuple(sorted(set(failed)))
        or type(diagnostic.horizons) is not tuple
        or len(diagnostic.horizons) != len(_SCHEDULE)
    ):
        raise ValueError("invalid development evidence structure")
    complete = {}
    for row, (role, horizon, keys) in zip(diagnostic.horizons, _SCHEDULE, strict=True):
        available = _covered_metrics(
            row,
            role,
            horizon,
            len(keys),
            failed,
            shared_simple=simple_family != "linear",
        )
        if available is not None:
            complete[role, horizon] = available
    ranked = sorted(
        (-metrics.absolute_error_excess_c, steps)
        for (role, steps), metrics in complete.items()
        if role == "validation"
    )
    if failed:
        reason = "failed-seed"
    elif len(complete) != len(_SCHEDULE):
        reason = "missing-keys"
    elif ranked[0][0] >= 0:
        reason = "nonpositive-excess"
    else:
        reason = None
    selected = ranked[0][1] if reason is None else None
    claimed_rank = diagnostic.validation_ranking
    claimed_selection = diagnostic.selected_horizon
    claimed_reason = diagnostic.ineligible_reason
    if (
        type(claimed_rank) is not tuple
        or len(claimed_rank) > len(_GAP_SHAPE)
        or any(type(steps) is not int for steps in claimed_rank)
        or claimed_rank != tuple(steps for _, steps in ranked)
        or (claimed_selection is not None and type(claimed_selection) is not int)
        or claimed_selection != selected
        or (claimed_reason is not None and type(claimed_reason) is not str)
        or claimed_reason != reason
    ):
        raise ValueError("development ranking or selection is inconsistent")
    if selected is None:
        return None
    train_bias = complete["train", selected].candidate_bias_c
    return selected, _PULSE_MAGNITUDE if train_bias <= 0 else -_PULSE_MAGNITUDE


def _group_recipe(group: _Group, horizon: int, magnitude: int) -> dict[str, object]:
    group_id, role, seed, temperatures, humidities = group
    direction = "positive" if magnitude > 0 else "negative"
    start = _START_BY_HORIZON[horizon]
    members = []
    for variant, pulses in (
        ("neutral", ()),
        ("stress", (HeatPulse(_PULSE_ROOM, start, 1, magnitude),)),
    ):
        series = (
            f"gap-stress-v{_RECIPE_REVISION}-h{horizon}-{direction}-"
            f"{group_id}-{variant}"
        )
        config = GeneratorConfig(
            series,
            seed,
            _ROWS_PER_SERIES,
            temperatures,
            humidities,
            pulses,
            _NOISE_MILLICELSIUS,
            _DROPOUTS,
            None,
        )
        fixture = generate_fixture(config)
        if fixture.generator_version != _GENERATOR_VERSION:
            raise ValueError("stress recipe requires task generator version 1")
        members.append(
            {
                "variant": variant,
                "series_id": series,
                "pulses": tuple(
                    (
                        pulse.room,
                        pulse.start_step,
                        pulse.duration_steps,
                        pulse.magnitude_millicelsius,
                    )
                    for pulse in pulses
                ),
                "source_id": fixture.source_id,
            }
        )
    return {
        "group_id": group_id,
        "role": role,
        "seed": seed,
        "rows_per_series": _ROWS_PER_SERIES,
        "temperature_offsets_millicelsius": temperatures,
        "humidity_offsets_millipercent": humidities,
        "noise_millicelsius": _NOISE_MILLICELSIUS,
        "dropout_events": tuple(
            (event.channel, event.start_step, event.duration_steps)
            for event in _DROPOUTS
        ),
        "t4_outage_threshold_millicelsius": None,
        "members": members,
    }


def produce_paired_stress_recipe(
    diagnostic: DevelopmentDiagnostic,
) -> PairedStressRecipe | None:
    """Build the fixed recipe only for a consistent eligible diagnostic."""
    selection = _selection(diagnostic)
    if selection is None:
        return None
    horizon, magnitude = selection
    recipe = {
        "recipe_revision": _RECIPE_REVISION,
        "generator": {"name": "sensor-gap-task", "version": _GENERATOR_VERSION},
        "selection": {
            "horizon_steps": horizon,
            "gap_start_step": _START_BY_HORIZON[horizon],
            "pulse_millicelsius": magnitude,
        },
        "limits": {
            "series": 6,
            "rows_per_series": _ROWS_PER_SERIES,
            "total_rows": 6 * _ROWS_PER_SERIES,
            "event_records_per_series": 3,
            "event_step_applications_per_series": 5,
            "total_event_records": 15,
            "total_event_step_applications": 27,
            "recipe_bytes": _MAX_RECIPE_BYTES,
        },
        "groups": tuple(_group_recipe(group, horizon, magnitude) for group in _GROUPS),
    }
    encoded = json.dumps(
        recipe, sort_keys=True, separators=(",", ":"), allow_nan=False
    ).encode("utf-8")
    if len(encoded) > _MAX_RECIPE_BYTES:
        raise ValueError("paired stress recipe exceeds its byte limit")
    return PairedStressRecipe(encoded, hashlib.sha256(encoded).hexdigest())
