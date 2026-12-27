"""Immutable public result records for a bounded per-gap comparison."""

from __future__ import annotations

import math
import sys
from dataclasses import dataclass
from numbers import Real

type ProjectedRow = tuple[float, float, float, float, float, float, float, float] | None
_SPLITS = ("train", "validation", "test")
_RAW_BOUNDS = (
    (-50.0, 60.0),
    (1.0, 71.0),
    (-110.0, 110.0),
    (-100.0, 100.0),
    (-110.0, 110.0),
    (-110.0, 110.0),
    (-100.0, 100.0),
    (0.0, 220.0),
)


def _finite_number(value: object, name: str) -> float:
    if isinstance(value, bool) or not isinstance(value, Real):
        raise TypeError(f"{name} must be a finite non-boolean real number")
    try:
        converted = float(value)
    except (OverflowError, TypeError, ValueError) as error:
        raise ValueError(f"{name} must be finite") from error
    if not math.isfinite(converted):
        raise ValueError(f"{name} must be finite")
    return converted


def _split(value: object) -> str:
    if not isinstance(value, str) or value not in _SPLITS:
        raise ValueError("split must be train, validation, or test")
    return value


def _gap_rows(value: object, name: str, *, raw: bool) -> tuple[ProjectedRow, ...]:
    if not isinstance(value, tuple):
        raise TypeError(f"{name} must be an immutable tuple")
    if len(value) not in (3, 12, 36):
        raise ValueError(f"{name} must contain 3, 12, or 36 rows")
    rows: list[ProjectedRow] = []
    for row_index, row in enumerate(value):
        if row is None:
            rows.append(None)
            continue
        if not isinstance(row, tuple):
            raise TypeError(f"{name}[{row_index}] must be an immutable tuple or None")
        if len(row) != 8:
            raise ValueError(f"{name}[{row_index}] must contain eight values")
        converted: list[float] = []
        for field_index, field in enumerate(row):
            cell = _finite_number(field, f"{name}[{row_index}][{field_index}]")
            if raw:
                low, high = _RAW_BOUNDS[field_index]
                if not low <= cell <= high:
                    raise ValueError(
                        f"{name}[{row_index}][{field_index}] must be in [{low}, {high}]"
                    )
            converted.append(cell)
        rows.append(tuple(converted))  # type: ignore[arg-type]
    return tuple(rows)


@dataclass(frozen=True, slots=True)
class ProjectedGap:
    """One split-tagged, row-aligned projection for a masked gap."""

    split: str
    rows: tuple[ProjectedRow, ...]

    def __post_init__(self) -> None:
        object.__setattr__(self, "split", _split(self.split))
        object.__setattr__(self, "rows", _gap_rows(self.rows, "rows", raw=True))


@dataclass(frozen=True, slots=True)
class ScaledGap:
    """One split-tagged gap in the normalized numeric domain."""

    split: str
    rows: tuple[ProjectedRow, ...]

    def __post_init__(self) -> None:
        object.__setattr__(self, "split", _split(self.split))
        object.__setattr__(self, "rows", _gap_rows(self.rows, "rows", raw=False))


@dataclass(frozen=True, slots=True)
class FeatureScaler:
    """Fixed per-column training means and positive scales."""

    means: tuple[float, float, float, float, float, float, float, float]
    scales: tuple[float, float, float, float, float, float, float, float]

    def __post_init__(self) -> None:
        for name, values in (("means", self.means), ("scales", self.scales)):
            if not isinstance(values, tuple) or len(values) != 8:
                raise ValueError(f"{name} must be an immutable eight-value tuple")
            converted = tuple(
                _finite_number(value, f"{name}[{index}]")
                for index, value in enumerate(values)
            )
            if name == "scales" and any(
                value < sys.float_info.min for value in converted
            ):
                raise ValueError(
                    "scales must be at least the smallest normal positive float"
                )
            object.__setattr__(self, name, converted)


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
