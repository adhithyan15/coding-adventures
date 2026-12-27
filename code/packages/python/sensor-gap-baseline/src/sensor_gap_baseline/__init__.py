"""Bounded carry-forward and observed neighbor-change baseline API."""

from sensor_gap_baseline.core import compare_baselines
from sensor_gap_baseline.features import fit_scaler, project_gap, transform
from sensor_gap_baseline.models import (
    BaselineReport,
    FeatureScaler,
    MethodSummary,
    ProjectedGap,
    ScaledGap,
    StepEstimate,
)

__all__ = [
    "BaselineReport",
    "FeatureScaler",
    "MethodSummary",
    "ProjectedGap",
    "ScaledGap",
    "StepEstimate",
    "compare_baselines",
    "fit_scaler",
    "project_gap",
    "transform",
]
