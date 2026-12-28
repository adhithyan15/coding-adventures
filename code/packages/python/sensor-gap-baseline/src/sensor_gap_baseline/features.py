"""Bounded observed-feature projection and training-only scaling."""

from __future__ import annotations

import math
import sys
from collections.abc import Sequence

from rank_statistics import median
from sensor_gap_task import MaskedExample, SensorRow, SplitAssignment

from sensor_gap_baseline.core import _validate_call
from sensor_gap_baseline.models import FeatureScaler, ProjectedGap, ScaledGap

MAX_PROJECTED_ROWS = 10_000
_ALLOWED_ROOM_INDEXES = (0, 1, 2, 4, 6, 7, 8)


def _project_rows(
    features: Sequence[object],
    preceding_t4: float | None,
    anchor_temperatures: tuple[float | None, ...] | None,
    anchor_humidities: tuple[float | None, ...] | None,
) -> tuple[tuple[float, float, float, float, float, float, float, float] | None, ...]:
    """Compute from validated observed inputs only; labels are not an argument."""
    rows = []
    for feature in features:
        if preceding_t4 is None:
            rows.append(None)
            continue
        elapsed = float(feature.elapsed_steps)
        if anchor_temperatures is None or anchor_humidities is None:
            rows.append((preceding_t4, elapsed, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0))
            continue
        current = feature.neighbors
        temperature_changes = tuple(
            current[index] - anchor_temperatures[index]
            for index in range(7)
            if current[index] is not None and anchor_temperatures[index] is not None
        )
        humidity_changes = tuple(
            current[7 + index] - anchor_humidities[index]
            for index in range(7)
            if current[7 + index] is not None and anchor_humidities[index] is not None
        )
        median_temperature = median(temperature_changes) if temperature_changes else 0.0
        median_humidity = median(humidity_changes) if humidity_changes else 0.0
        temperature_mad = (
            median(
                tuple(abs(value - median_temperature) for value in temperature_changes)
            )
            if temperature_changes
            else 0.0
        )
        t5 = (
            current[3] - anchor_temperatures[3]
            if (current[3] is not None and anchor_temperatures[3] is not None)
            else 0.0
        )
        t3 = (
            current[2] - anchor_temperatures[2]
            if (current[2] is not None and anchor_temperatures[2] is not None)
            else 0.0
        )
        rh5 = (
            current[10] - anchor_humidities[3]
            if (current[10] is not None and anchor_humidities[3] is not None)
            else 0.0
        )
        rows.append(
            (
                preceding_t4,
                elapsed,
                median_temperature,
                median_humidity,
                t5,
                t3,
                rh5,
                temperature_mad,
            )
        )
    return tuple(rows)


def _revalidate_projected(gap: ProjectedGap) -> ProjectedGap:
    if not isinstance(gap, ProjectedGap):
        raise TypeError("projected_gap must be a ProjectedGap")
    return ProjectedGap(gap.split, gap.rows)


def _revalidate_scaler(scaler: FeatureScaler) -> FeatureScaler:
    if not isinstance(scaler, FeatureScaler):
        raise TypeError("scaler must be a FeatureScaler")
    return FeatureScaler(scaler.means, scaler.scales)


def project_gap(
    example: MaskedExample,
    *,
    series_id: str,
    gap_start_step: int,
    assignment: SplitAssignment,
    anchor: SensorRow | None = None,
) -> ProjectedGap:
    """Project validated observed gap inputs into the fixed eight-field view."""
    _, preceding_t4, _, anchor_temperatures = _validate_call(
        example,
        series_id=series_id,
        gap_start_step=gap_start_step,
        assignment=assignment,
        anchor=anchor,
    )
    anchor_humidities = (
        tuple(anchor.humidities_percent[index] for index in _ALLOWED_ROOM_INDEXES)
        if anchor is not None
        else None
    )
    rows = _project_rows(
        example.features,
        preceding_t4,
        anchor_temperatures,
        anchor_humidities,
    )
    return ProjectedGap(example.split, rows)


def fit_scaler(projected_gaps: tuple[ProjectedGap, ...]) -> FeatureScaler:
    """Fit a population scaler from bounded training-only projected rows."""
    if not isinstance(projected_gaps, tuple):
        raise TypeError("projected_gaps must be an immutable tuple")
    if not projected_gaps:
        raise ValueError("projected_gaps must not be empty")
    total_rows = 0
    for gap in projected_gaps:
        if not isinstance(gap, ProjectedGap):
            raise TypeError("projected_gaps must contain ProjectedGap records")
        if not isinstance(gap.rows, tuple):
            raise TypeError("projected gap rows must be an immutable tuple")
        total_rows += len(gap.rows)
        if total_rows > MAX_PROJECTED_ROWS:
            raise ValueError("projected row slot limit exceeded")
    if any(gap.split != "train" for gap in projected_gaps):
        raise ValueError("scaler fitting accepts training gaps only")

    checked = tuple(_revalidate_projected(gap) for gap in projected_gaps)
    columns: list[list[float]] = [[] for _ in range(8)]
    for gap in checked:
        for row in gap.rows:
            if row is None:
                continue
            for index, value in enumerate(row):
                columns[index].append(value)
    if not columns[0]:
        raise ValueError("at least one non-abstaining training row is required")

    means = tuple(math.fsum(values) / len(values) for values in columns)
    scales = []
    for values, mean in zip(columns, means, strict=True):
        if all(value == values[0] for value in values):
            scales.append(1.0)
            continue
        deviations = tuple(value - mean for value in values)
        scale = math.hypot(*deviations) / math.sqrt(len(values))
        if not math.isfinite(scale) or scale < sys.float_info.min:
            raise ValueError(
                "computed scale is not a representable positive normal float"
            )
        scales.append(scale)
    return FeatureScaler(means, tuple(scales))


def transform(projected_gap: ProjectedGap, scaler: FeatureScaler) -> ScaledGap:
    """Apply a fitted scaler while preserving row order and abstentions."""
    checked_gap = _revalidate_projected(projected_gap)
    checked_scaler = _revalidate_scaler(scaler)
    transformed = []
    for row in checked_gap.rows:
        if row is None:
            transformed.append(None)
            continue
        values = []
        for index, value in enumerate(row):
            numerator = value - checked_scaler.means[index]
            if not math.isfinite(numerator):
                raise ValueError("normalization intermediate must be finite")
            normalized = numerator / checked_scaler.scales[index]
            if not math.isfinite(normalized):
                raise ValueError("normalized feature must be finite")
            values.append(normalized)
        transformed.append(tuple(values))
    return ScaledGap(checked_gap.split, tuple(transformed))
