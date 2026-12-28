"""Verify a bounded development prefix before projecting its fixed windows."""

from __future__ import annotations

import hashlib
import struct
from dataclasses import dataclass, replace

from sensor_gap_baseline import ProjectedGap, project_gap
from sensor_gap_task import (
    SensorRow,
    SplitAssignment,
    TaskManifest,
    mask_gap,
    task_manifest,
)

from sensor_gap_comparison.cases import _DEVELOPMENT_BLOCKS, _GAP_SHAPE
from sensor_gap_comparison.replay_inputs import (
    _SERIES,
    _TRAIN,
    _VALIDATION,
    DevelopmentPrefixIdentity,
    _prefix_record,
)

__all__ = [
    "DevelopmentProjection",
    "DevelopmentWindow",
    "DevelopmentWindowLabels",
    "project_verified_development_prefix",
]

_ROOM_COUNT = 9
_EXCLUDED_ROOM_INDEX = 5
_UINT32 = struct.Struct("<I")
_BINARY64 = struct.Struct("<d")
_PREFIX_HEADER = (
    b"sensor-gap-development-prefix-v1\0"
    + _SERIES.encode("ascii")
    + b"\0"
    + struct.pack("<4I", *_TRAIN, *_VALIDATION)
)


@dataclass(frozen=True, slots=True)
class DevelopmentWindow:
    """One fixed label-free feature window and its observed anchor step."""

    role: str
    block: int
    start_step: int
    gap_steps: int
    anchor_step: int
    features: ProjectedGap


@dataclass(frozen=True, slots=True)
class DevelopmentWindowLabels:
    """T4 targets keyed to one projected window."""

    role: str
    start_step: int
    values_c: tuple[float, ...]


@dataclass(frozen=True, slots=True)
class DevelopmentProjection:
    """An admitted development identity, windows and separate labels."""

    prefix: DevelopmentPrefixIdentity
    windows: tuple[DevelopmentWindow, ...]
    labels: tuple[DevelopmentWindowLabels, ...]


def _channel_frame(values: object, low: float, high: float) -> bytes:
    if type(values) is not tuple or len(values) != _ROOM_COUNT:
        raise ValueError(
            "development SensorRow channels must be fixed nine-value tuples"
        )
    if values[_EXCLUDED_ROOM_INDEX] is not None:
        raise ValueError("room-six channels must remain omitted from the indoor prefix")
    frame = bytearray()
    for value in values:
        if value is None:
            frame.append(0)
        else:
            if type(value) is not float or not low <= value <= high:
                raise ValueError(
                    "development SensorRow channel is outside its finite bound"
                )
            frame.append(1)
            frame.extend(_BINARY64.pack(value))
    return bytes(frame)


def _verified_rows(
    rows: tuple[SensorRow, ...], trusted_prefix: DevelopmentPrefixIdentity
) -> None:
    # A tuple length check precedes all row access, including malformed
    # overlength tuples carrying rows outside the development extent.
    if type(rows) is not tuple or len(rows) != _VALIDATION[1]:
        raise ValueError("development prefix must contain exactly 6912 typed rows")
    _prefix_record(trusted_prefix)
    digest = hashlib.sha256(_PREFIX_HEADER)
    for step, row in enumerate(rows):
        if type(row) is not SensorRow:
            raise ValueError("development prefix must contain SensorRow records")
        series = getattr(row, "series_id", None)
        index = getattr(row, "step", None)
        if (
            type(series) is not str
            or series != _SERIES
            or type(index) is not int
            or index != step
        ):
            raise ValueError(
                "development prefix must keep its exact series and original steps"
            )
        digest.update(_UINT32.pack(step))
        digest.update(_channel_frame(getattr(row, "temperatures_c", None), -50.0, 60.0))
        digest.update(
            _channel_frame(getattr(row, "humidities_percent", None), 0.0, 100.0)
        )
    if digest.hexdigest() != trusted_prefix.sha256:
        raise ValueError("development prefix digest differs from the trusted identity")


def _window(
    rows: tuple[SensorRow, ...],
    manifest: TaskManifest,
    assignment: SplitAssignment,
    block: int,
    start: int,
    length: int,
) -> tuple[DevelopmentWindow, DevelopmentWindowLabels]:
    masked = mask_gap(rows, start, length, manifest, assignment)
    values = tuple(target for target in masked.targets if target is not None)
    if len(values) != length:
        raise ValueError("development window has an unknown T4 label")
    elapsed = masked.features[0].elapsed_steps
    if elapsed is None:
        raise ValueError("development window has no observed T4 anchor")
    anchor_step = start - elapsed
    features = project_gap(
        replace(masked, targets=(None,) * length, label_available=(False,) * length),
        series_id=_SERIES,
        gap_start_step=start,
        assignment=assignment,
        anchor=rows[anchor_step],
    )
    return (
        DevelopmentWindow(
            assignment.group, block, start, length, anchor_step, features
        ),
        DevelopmentWindowLabels(assignment.group, start, values),
    )


def project_verified_development_prefix(
    rows: tuple[SensorRow, ...], trusted_prefix: DevelopmentPrefixIdentity
) -> DevelopmentProjection:
    """Match exactly the admitted development rows and return 18 projections."""
    _verified_rows(rows, trusted_prefix)
    manifest = task_manifest()
    windows: list[DevelopmentWindow] = []
    labels: list[DevelopmentWindowLabels] = []
    # Reuse the diagnostic's exact block schedule, without proportionally
    # splitting this already delimited prefix or creating a held-out role.
    for (role, blocks), (first, stop) in zip(
        _DEVELOPMENT_BLOCKS, (_TRAIN, _VALIDATION), strict=True
    ):
        assignment = SplitAssignment(
            _SERIES,
            role,
            first,
            stop,
            first + manifest.purge_steps,
            stop - min(manifest.gap_steps),
        )
        for block, offset in enumerate(blocks):
            for start, length in _GAP_SHAPE:
                window, targets = _window(
                    rows, manifest, assignment, block, offset + start, length
                )
                windows.append(window)
                labels.append(targets)
    return DevelopmentProjection(trusted_prefix, tuple(windows), tuple(labels))
