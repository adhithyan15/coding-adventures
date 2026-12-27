"""Public feature and scaling surface, pending the implementation phase."""

from __future__ import annotations

from sensor_gap_task import MaskedExample, SensorRow, SplitAssignment

from sensor_gap_baseline.models import FeatureScaler, ProjectedGap, ScaledGap


def project_gap(
    example: MaskedExample,
    *,
    series_id: str,
    gap_start_step: int,
    assignment: SplitAssignment,
    anchor: SensorRow | None = None,
) -> ProjectedGap:
    """Project validated observed gap inputs into the fixed eight-field view."""
    raise NotImplementedError("feature projection implementation is pending")


def fit_scaler(projected_gaps: tuple[ProjectedGap, ...]) -> FeatureScaler:
    """Fit a population scaler from bounded training-only projected rows."""
    raise NotImplementedError("training-only scaler implementation is pending")


def transform(projected_gap: ProjectedGap, scaler: FeatureScaler) -> ScaledGap:
    """Apply a fitted scaler while preserving row order and abstentions."""
    raise NotImplementedError("fixed scaler transform implementation is pending")
