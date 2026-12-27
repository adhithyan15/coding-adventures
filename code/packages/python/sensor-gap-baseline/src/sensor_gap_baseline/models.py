"""Immutable public result records for a bounded per-gap comparison."""

from __future__ import annotations

from dataclasses import dataclass
from typing import TypeAlias

ProjectedRow: TypeAlias = tuple[float, float, float, float, float, float, float, float] | None


@dataclass(frozen=True, slots=True)
class ProjectedGap:
    """One split-tagged, row-aligned projection for a masked gap."""

    split: str
    rows: tuple[ProjectedRow, ...]


@dataclass(frozen=True, slots=True)
class ScaledGap:
    """One split-tagged gap in the normalized numeric domain."""

    split: str
    rows: tuple[ProjectedRow, ...]


@dataclass(frozen=True, slots=True)
class FeatureScaler:
    """Fixed per-column training means and positive scales."""

    means: tuple[float, float, float, float, float, float, float, float]
    scales: tuple[float, float, float, float, float, float, float, float]


@dataclass(frozen=True, slots=True)
class StepEstimate:
    """One pair of predictions and the neighbor method's fallback marker."""

    step: int
    carry_forward_prediction: float | None
    neighbor_change_prediction: float | None
    neighbor_fallback: bool


@dataclass(frozen=True, slots=True)
class MethodSummary:
    """Prediction coverage and label-scored error for one method."""

    prediction_count: int
    scorable_count: int
    abstention_count: int
    fallback_count: int
    mae: float | None


@dataclass(frozen=True, slots=True)
class BaselineReport:
    """Bounded per-gap estimates and paired score summary."""

    estimates: tuple[StepEstimate, ...]
    carry_forward: MethodSummary
    neighbor_change: MethodSummary
    paired_count: int
    paired_mae_difference: float | None
