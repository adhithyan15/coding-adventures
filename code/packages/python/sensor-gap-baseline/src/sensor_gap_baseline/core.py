"""Public comparison entry point, intentionally awaiting implementation."""

from __future__ import annotations

from sensor_gap_task import SensorRow, SplitAssignment
from sensor_gap_task import MaskedExample

from sensor_gap_baseline.models import BaselineReport


def compare_baselines(
    example: MaskedExample,
    *,
    series_id: str,
    gap_start_step: int,
    assignment: SplitAssignment,
    anchor: SensorRow | None = None,
) -> BaselineReport:
    """Compare carry-forward and common-neighbor change for one masked gap."""
    raise NotImplementedError("baseline comparison is not implemented yet")
