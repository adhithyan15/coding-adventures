"""Validate and compare two bounded estimates over one masked sensor gap.

Prediction is deliberately split from scoring. The predictor receives only
observable feature/context values and an optional observed anchor row. Target
labels enter the later score calculation after every prediction is fixed.
"""

from __future__ import annotations

import math
import re
from collections.abc import Sequence
from numbers import Real

from rank_statistics import median
from sensor_gap_task import MaskedExample, ModelFeatures, SensorRow, SplitAssignment

from sensor_gap_baseline.models import BaselineReport, MethodSummary, StepEstimate

MAX_ROWS = 10_000
PURGE_STEPS = 36
ALLOWED_GAPS = (3, 12, 36)
SERIES_ID_PATTERN = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]{0,63}\Z")
TEMPERATURE_ANCHOR_INDEXES = (0, 1, 2, 4, 6, 7, 8)


def _strict_int(value: object, name: str) -> int:
    """Accept only actual integers, never bools or numeric lookalikes."""
    if isinstance(value, bool) or not isinstance(value, int):
        raise TypeError(f"{name} must be an integer")
    return value


def _series_id(value: object, name: str) -> str:
    """Check the task's bounded ASCII identity spelling at this boundary."""
    if not isinstance(value, str) or SERIES_ID_PATTERN.fullmatch(value) is None:
        raise ValueError(f"{name} must be a bounded 1–64 character ASCII id")
    return value


def _finite_number(value: object, name: str, low: float, high: float) -> float | None:
    """Reject booleans, non-real values, non-finite numbers, and bad units."""
    if value is None:
        return None
    if isinstance(value, bool) or not isinstance(value, Real):
        raise TypeError(f"{name} must be a finite non-boolean number or None")
    try:
        converted = float(value)
    except (OverflowError, TypeError, ValueError) as error:
        raise ValueError(f"{name} must be finite and in [{low}, {high}]") from error
    if not math.isfinite(converted) or not low <= converted <= high:
        raise ValueError(f"{name} must be finite and in [{low}, {high}]")
    return converted


def _validate_assignment(assignment: SplitAssignment) -> None:
    """Require canonical parent purge bounds instead of trusting stored bounds."""
    if not isinstance(assignment, SplitAssignment):
        raise TypeError("assignment must be a SplitAssignment")
    _series_id(assignment.series_id, "assignment.series_id")
    if assignment.group not in ("train", "validation", "test"):
        raise ValueError("assignment.group must be train, validation, or test")
    for name in (
        "first_step",
        "stop_step",
        "valid_gap_start_min",
        "valid_gap_start_max",
    ):
        _strict_int(getattr(assignment, name), f"assignment.{name}")
    if not 0 <= assignment.first_step <= assignment.stop_step <= MAX_ROWS:
        raise ValueError("assignment boundaries must be ordered within max_rows")
    expected_min = assignment.first_step + PURGE_STEPS
    expected_max = assignment.stop_step - min(ALLOWED_GAPS)
    if assignment.valid_gap_start_min != expected_min:
        raise ValueError("assignment minimum must equal first_step plus purge_steps")
    if assignment.valid_gap_start_max != expected_max:
        raise ValueError("assignment maximum must equal stop_step minus shortest gap")
    if not (
        0
        <= assignment.valid_gap_start_min
        <= assignment.valid_gap_start_max
        <= MAX_ROWS
    ):
        raise ValueError("assignment must have a nonempty bounded eligible start range")


def _validate_example(example: MaskedExample) -> tuple[float | None, ...]:
    """Validate parent records, returning labels only for the later score path."""
    if not isinstance(example, MaskedExample):
        raise TypeError("example must be a MaskedExample")
    gap_steps = _strict_int(example.gap_steps, "example.gap_steps")
    if gap_steps not in ALLOWED_GAPS:
        raise ValueError("example.gap_steps must be one of 3, 12, or 36")
    if example.masked_channels != ("T4", "RH_4"):
        raise ValueError("example must mask exactly T4 and RH_4")
    if not isinstance(example.split, str):
        raise TypeError("example.split must be a string")
    for name, values in (
        ("features", example.features),
        ("targets", example.targets),
        ("label_available", example.label_available),
    ):
        if not isinstance(values, tuple) or len(values) != gap_steps:
            raise ValueError(f"example.{name} must be a tuple matching gap_steps")

    labels: list[float | None] = []
    for offset, (feature, target, available) in enumerate(
        zip(example.features, example.targets, example.label_available, strict=True)
    ):
        if not isinstance(feature, ModelFeatures):
            raise TypeError(f"features[{offset}] must be a ModelFeatures")
        neighbors = feature.neighbors
        if not isinstance(neighbors, tuple) or len(neighbors) != 14:
            raise ValueError(f"features[{offset}].neighbors must contain 14 values")
        for index, value in enumerate(neighbors):
            bounds = (-50.0, 60.0) if index < 7 else (0.0, 100.0)
            _finite_number(value, f"features[{offset}].neighbors[{index}]", *bounds)
        preceding = _finite_number(
            feature.preceding_t4_c, f"features[{offset}].preceding_t4_c", -50.0, 60.0
        )
        if feature.elapsed_steps is not None:
            _strict_int(feature.elapsed_steps, f"features[{offset}].elapsed_steps")
            if feature.elapsed_steps < 1:
                raise ValueError("elapsed_steps must be positive or None")
        if (preceding is None) != (feature.elapsed_steps is None):
            raise ValueError("preceding T4 and elapsed_steps must be present together")

        converted_target = _finite_number(target, f"targets[{offset}]", -50.0, 60.0)
        if type(available) is not bool:
            raise TypeError(f"label_available[{offset}] must be a bool")
        if available != (converted_target is not None):
            raise ValueError("label availability must agree with target presence")
        labels.append(converted_target)
    return tuple(labels)


def _validate_anchor_values(anchor: SensorRow) -> tuple[float | None, ...]:
    """Validate the complete row, then return only allowed temperature neighbors."""
    _series_id(anchor.series_id, "anchor.series_id")
    _strict_int(anchor.step, "anchor.step")
    if not isinstance(anchor.temperatures_c, tuple) or len(anchor.temperatures_c) != 9:
        raise ValueError("anchor temperatures_c must contain nine values")
    if (
        not isinstance(anchor.humidities_percent, tuple)
        or len(anchor.humidities_percent) != 9
    ):
        raise ValueError("anchor humidities_percent must contain nine values")
    temperatures = tuple(
        _finite_number(value, f"anchor.temperature[{room_index}]", -50.0, 60.0)
        for room_index, value in enumerate(anchor.temperatures_c)
    )
    for room_index, value in enumerate(anchor.humidities_percent):
        _finite_number(value, f"anchor.humidity[{room_index}]", 0.0, 100.0)
    return tuple(temperatures[room_index] for room_index in TEMPERATURE_ANCHOR_INDEXES)


def _validate_call(
    example: MaskedExample,
    *,
    series_id: str,
    gap_start_step: int,
    assignment: SplitAssignment,
    anchor: SensorRow | None,
) -> tuple[
    tuple[float | None, ...],
    float | None,
    int | None,
    tuple[float | None, ...] | None,
]:
    """Validate public metadata and return only the predictor's context."""
    caller_series = _series_id(series_id, "series_id")
    _strict_int(gap_start_step, "gap_start_step")
    labels = _validate_example(example)
    _validate_assignment(assignment)
    if caller_series != assignment.series_id:
        raise ValueError("series_id must match assignment.series_id")
    if example.split != assignment.group:
        raise ValueError("example.split must match assignment.group")
    if not 0 <= gap_start_step <= MAX_ROWS:
        raise ValueError("gap_start_step must be in [0, max_rows]")
    gap_stop = gap_start_step + example.gap_steps
    if gap_start_step < assignment.first_step + PURGE_STEPS:
        raise ValueError("gap start precedes the canonical purge minimum")
    if gap_start_step > assignment.stop_step - min(ALLOWED_GAPS):
        raise ValueError("gap start exceeds the canonical eligible maximum")
    if gap_start_step < assignment.first_step or gap_stop > assignment.stop_step:
        raise ValueError("the full gap must remain inside its assigned split")

    context: list[float | None] = []
    elapsed: list[int | None] = []
    for feature in example.features:
        context.append(
            _finite_number(feature.preceding_t4_c, "preceding T4 context", -50.0, 60.0)
        )
        elapsed.append(feature.elapsed_steps)
    has_context = [value is not None for value in context]
    if any(has_context) and not all(has_context):
        raise ValueError("preceding T4 context must be consistently present")
    if not any(has_context):
        if anchor is not None:
            raise ValueError("an anchor row is invalid when context is absent")
        return labels, None, None, None

    preceding_value = context[0]
    anchor_steps: set[int] = set()
    for offset, elapsed_value in enumerate(elapsed):
        if context[offset] != preceding_value:
            raise ValueError("one gap must use one preceding T4 value")
        anchor_steps.add(gap_start_step + offset - elapsed_value)
    if len(anchor_steps) != 1:
        raise ValueError("one gap must resolve to one observed anchor index")
    anchor_step = anchor_steps.pop()
    lower_anchor = max(assignment.first_step, gap_start_step - PURGE_STEPS)
    if not lower_anchor <= anchor_step <= gap_start_step - 1:
        raise ValueError("anchor index must be in the bounded purged context")
    anchor_neighbors: tuple[float | None, ...] | None = None
    if anchor is not None:
        if not isinstance(anchor, SensorRow):
            raise TypeError("anchor must be a SensorRow or None")
        if anchor.series_id != caller_series:
            raise ValueError("anchor.series_id must match series_id")
        if anchor.step != anchor_step:
            raise ValueError("anchor.step does not match the derived anchor index")
        anchor_neighbors = _validate_anchor_values(anchor)
        anchor_t4 = _finite_number(anchor.temperatures_c[3], "anchor T4", -50.0, 60.0)
        if anchor_t4 is None or anchor_t4 != preceding_value:
            raise ValueError("anchor T4 must equal the preceding observed T4 context")
    return labels, preceding_value, anchor_step, anchor_neighbors


def _predict(
    features: Sequence[object],
    preceding_t4: float | None,
    anchor_neighbors: tuple[float | None, ...] | None,
) -> tuple[tuple[float | None, float | None, bool], ...]:
    """Compute predictions from features only; this function never sees labels."""
    predictions: list[tuple[float | None, float | None, bool]] = []
    for feature in features:
        if preceding_t4 is None:
            predictions.append((None, None, False))
            continue
        carry = preceding_t4
        changes: list[float] = []
        if anchor_neighbors is not None:
            for position, anchor_value in enumerate(anchor_neighbors):
                current_value = feature.neighbors[position]
                if anchor_value is not None and current_value is not None:
                    changes.append(float(current_value) - anchor_value)
        if changes:
            adjusted = carry + median(changes)
            if not math.isfinite(adjusted):
                raise ValueError("neighbor-change prediction must be finite")
            predictions.append((carry, adjusted, False))
        else:
            predictions.append((carry, carry, True))
    return tuple(predictions)


def _summarize_method(
    predictions: tuple[float | None, ...],
    targets: tuple[float | None, ...],
    fallback_flags: tuple[bool, ...],
) -> MethodSummary:
    """Score one already-computed prediction stream against separate labels."""
    scored_errors = [
        abs(prediction - target)
        for prediction, target in zip(predictions, targets, strict=True)
        if prediction is not None and target is not None
    ]
    if any(not math.isfinite(error) for error in scored_errors):
        raise ValueError("absolute prediction errors must be finite")
    return MethodSummary(
        prediction_count=sum(prediction is not None for prediction in predictions),
        scorable_count=len(scored_errors),
        abstention_count=sum(prediction is None for prediction in predictions),
        fallback_count=sum(fallback_flags),
        mae=math.fsum(scored_errors) / len(scored_errors) if scored_errors else None,
    )


def _paired_difference(
    carry_predictions: tuple[float | None, ...],
    neighbor_predictions: tuple[float | None, ...],
    targets: tuple[float | None, ...],
) -> tuple[int, float | None]:
    """Compute paired error difference only where both predictions and label exist."""
    differences = [
        abs(neighbor - target) - abs(carry - target)
        for carry, neighbor, target in zip(
            carry_predictions, neighbor_predictions, targets, strict=True
        )
        if carry is not None and neighbor is not None and target is not None
    ]
    if any(not math.isfinite(value) for value in differences):
        raise ValueError("paired absolute error differences must be finite")
    paired_difference = (
        math.fsum(differences) / len(differences) if differences else None
    )
    return len(differences), paired_difference


def compare_baselines(
    example: MaskedExample,
    *,
    series_id: str,
    gap_start_step: int,
    assignment: SplitAssignment,
    anchor: SensorRow | None = None,
) -> BaselineReport:
    """Compare carry-forward and common-neighbor change for one masked gap.

    Feature-only predictions are completed first. The separate scoring helpers
    receive those frozen values plus labels, so targets cannot influence either
    estimate or its fallback/coverage decisions.
    """
    labels, preceding_t4, _, anchor_neighbors = _validate_call(
        example,
        series_id=series_id,
        gap_start_step=gap_start_step,
        assignment=assignment,
        anchor=anchor,
    )
    predicted = _predict(example.features, preceding_t4, anchor_neighbors)
    carry_predictions = tuple(item[0] for item in predicted)
    neighbor_predictions = tuple(item[1] for item in predicted)
    neighbor_fallbacks = tuple(item[2] for item in predicted)
    no_fallbacks = (False,) * example.gap_steps
    carry_summary = _summarize_method(carry_predictions, labels, no_fallbacks)
    neighbor_summary = _summarize_method(
        neighbor_predictions, labels, neighbor_fallbacks
    )
    paired_count, paired_difference = _paired_difference(
        carry_predictions, neighbor_predictions, labels
    )
    estimates = tuple(
        StepEstimate(
            step=gap_start_step + offset,
            carry_forward_prediction=carry,
            neighbor_change_prediction=neighbor,
            neighbor_fallback=fallback,
        )
        for offset, (carry, neighbor, fallback) in enumerate(predicted)
    )
    return BaselineReport(
        estimates=estimates,
        carry_forward=carry_summary,
        neighbor_change=neighbor_summary,
        paired_count=paired_count,
        paired_mae_difference=paired_difference,
    )
