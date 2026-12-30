"""Immutable values crossing the sensor-gap task's pure in-memory boundary.

Each record owns tuples rather than accepting caller-owned mutable lists. The
small amount of repeated validation here is intentional: these records are a
public API and may be constructed without going through the CSV or generator
entry points.
"""

from __future__ import annotations

import math
import re
from dataclasses import dataclass

SERIES_ID_PATTERN = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]{0,63}\Z")
ROOM_COUNT = 9
TEMPERATURE_CHANNELS = tuple(f"T{room}" for room in range(1, ROOM_COUNT + 1))
HUMIDITY_CHANNELS = tuple(f"RH_{room}" for room in range(1, ROOM_COUNT + 1))


def strict_int(value: object, name: str) -> int:
    """Reject bools as well as non-integers at every numeric API boundary."""
    if isinstance(value, bool) or not isinstance(value, int):
        raise TypeError(f"{name} must be an integer")
    return value


def valid_series_id(value: object) -> str:
    """Return a bounded ASCII identifier or fail before it reaches a result."""
    if not isinstance(value, str) or SERIES_ID_PATTERN.fullmatch(value) is None:
        raise ValueError(
            "series_id must be 1–64 ASCII letters, digits, '.', '_' or '-'"
        )
    return value


def _float_cell(value: object, name: str, low: float, high: float) -> float | None:
    if value is None:
        return None
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise TypeError(f"{name} must be a finite number or None")
    converted = float(value)
    if not math.isfinite(converted) or not low <= converted <= high:
        raise ValueError(f"{name} must be finite and in [{low}, {high}]")
    return converted


@dataclass(frozen=True, slots=True)
class HeatPulse:
    """A finite heat pulse applied to one room over a half-open interval."""

    room: int
    start_step: int
    duration_steps: int
    magnitude_millicelsius: int

    def __post_init__(self) -> None:
        strict_int(self.room, "room")
        strict_int(self.start_step, "start_step")
        strict_int(self.duration_steps, "duration_steps")
        strict_int(self.magnitude_millicelsius, "magnitude_millicelsius")
        if not 0 <= self.room < ROOM_COUNT:
            raise ValueError("room must be in [0, 8]")
        if not 0 <= self.start_step <= 1_999 or not 1 <= self.duration_steps <= 36:
            raise ValueError("pulse start must be in [0, 1999], duration in [1, 36]")
        if not -10_000 <= self.magnitude_millicelsius <= 10_000:
            raise ValueError("pulse magnitude must be in [-10000, 10000]")


@dataclass(frozen=True, slots=True)
class DropoutEvent:
    """A caller-selected unavailable channel over a half-open interval."""

    channel: str
    start_step: int
    duration_steps: int

    def __post_init__(self) -> None:
        if self.channel not in TEMPERATURE_CHANNELS + HUMIDITY_CHANNELS:
            raise ValueError("dropout channel must be a declared room sensor")
        strict_int(self.start_step, "start_step")
        strict_int(self.duration_steps, "duration_steps")
        if not 0 <= self.start_step <= 1_999 or not 1 <= self.duration_steps <= 36:
            raise ValueError("dropout start must be in [0, 1999], duration in [1, 36]")


@dataclass(frozen=True, slots=True)
class GeneratorConfig:
    """All choices needed to generate exactly one synthetic series."""

    series_id: str
    seed: int
    rows_per_series: int
    temperature_offsets_millicelsius: tuple[int, ...]
    humidity_offsets_millipercent: tuple[int, ...]
    pulses: tuple[HeatPulse, ...]
    noise_millicelsius: int
    dropout_events: tuple[DropoutEvent, ...]
    t4_outage_threshold_millicelsius: int | None

    def __post_init__(self) -> None:
        valid_series_id(self.series_id)
        strict_int(self.seed, "seed")
        if not 0 <= self.seed <= 0xFFFF_FFFF_FFFF_FFFF:
            raise ValueError("seed must be in unsigned 64-bit range")
        strict_int(self.rows_per_series, "rows_per_series")
        if not 1 <= self.rows_per_series <= 2_000:
            raise ValueError("rows_per_series must be in [1, 2000]")
        for name, values, low, high in (
            (
                "temperature offsets",
                self.temperature_offsets_millicelsius,
                -5_000,
                5_000,
            ),
            ("humidity offsets", self.humidity_offsets_millipercent, -10_000, 10_000),
        ):
            if not isinstance(values, tuple) or len(values) != ROOM_COUNT:
                raise ValueError(f"{name} must be a nine-int tuple")
            for value in values:
                strict_int(value, name)
                if not low <= value <= high:
                    raise ValueError(f"{name} must be in [{low}, {high}]")
        if not isinstance(self.pulses, tuple):
            raise TypeError("pulses must be an immutable tuple of HeatPulse records")
        if not isinstance(self.dropout_events, tuple):
            raise TypeError(
                "dropout_events must be an immutable tuple of DropoutEvent records"
            )
        if len(self.pulses) + len(self.dropout_events) > 100_000:
            raise ValueError("combined event record limit exceeded")
        if not all(isinstance(item, HeatPulse) for item in self.pulses):
            raise TypeError("pulses must be an immutable tuple of HeatPulse records")
        if not all(isinstance(item, DropoutEvent) for item in self.dropout_events):
            raise TypeError(
                "dropout_events must be an immutable tuple of DropoutEvent records"
            )
        strict_int(self.noise_millicelsius, "noise_millicelsius")
        if not 0 <= self.noise_millicelsius <= 1_000:
            raise ValueError("noise_millicelsius must be in [0, 1000]")
        if self.t4_outage_threshold_millicelsius is not None:
            strict_int(self.t4_outage_threshold_millicelsius, "T4 outage threshold")
            if not -50_000 <= self.t4_outage_threshold_millicelsius <= 60_000:
                raise ValueError("T4 outage threshold must be in [-50000, 60000]")


@dataclass(frozen=True, slots=True)
class SensorRow:
    """One indexed observation row; None means that sensor was unavailable."""

    series_id: str
    step: int
    temperatures_c: tuple[float | None, ...]
    humidities_percent: tuple[float | None, ...]

    def __post_init__(self) -> None:
        valid_series_id(self.series_id)
        strict_int(self.step, "step")
        if self.step < 0:
            raise ValueError("step must be nonnegative")
        if not isinstance(self.temperatures_c, tuple) or not isinstance(
            self.humidities_percent, tuple
        ):
            raise TypeError("sensor channel values must be immutable tuples")
        if len(self.temperatures_c) != ROOM_COUNT:
            raise ValueError("temperatures_c must contain nine values")
        if len(self.humidities_percent) != ROOM_COUNT:
            raise ValueError("humidities_percent must contain nine values")
        object.__setattr__(
            self,
            "temperatures_c",
            tuple(
                _float_cell(value, "temperature", -50.0, 60.0)
                for value in self.temperatures_c
            ),
        )
        object.__setattr__(
            self,
            "humidities_percent",
            tuple(
                _float_cell(value, "humidity", 0.0, 100.0)
                for value in self.humidities_percent
            ),
        )


@dataclass(frozen=True, slots=True)
class Fixture:
    """A generated observed series plus separately owned latent values."""

    rows: tuple[SensorRow, ...]
    truth_rows: tuple[SensorRow, ...]
    source_id: str
    generator_version: int
    series_id: str
    seed: int
    building_parameters: tuple[object, ...]
    parameters: tuple[object, ...]
    missingness: tuple[tuple[int, str], ...]

    def __post_init__(self) -> None:
        if not isinstance(self.rows, tuple) or not isinstance(self.truth_rows, tuple):
            raise TypeError("fixture observed and truth rows must be immutable tuples")
        if not isinstance(self.parameters, tuple) or not isinstance(
            self.building_parameters, tuple
        ):
            raise TypeError("fixture parameter vectors must be immutable tuples")
        if not isinstance(self.missingness, tuple):
            raise TypeError("fixture missingness must be an immutable tuple")


@dataclass(frozen=True, slots=True)
class TaskManifest:
    """Frozen feature, data, split and allocation contract for version 1."""

    version: int
    header: tuple[str, ...]
    units: tuple[tuple[str, str], ...]
    feature_names: tuple[str, ...]
    gap_steps: tuple[int, ...]
    split_mode: tuple[str, ...]
    purge_steps: int
    limits: tuple[tuple[str, int], ...]


@dataclass(frozen=True, slots=True)
class SplitAssignment:
    """Half-open row group and its shortest-gap eligible start range."""

    series_id: str
    group: str
    first_step: int
    stop_step: int
    valid_gap_start_min: int
    valid_gap_start_max: int

    def __post_init__(self) -> None:
        valid_series_id(self.series_id)
        if self.group not in ("train", "validation", "test"):
            raise ValueError("group must be train, validation or test")
        for name in (
            "first_step",
            "stop_step",
            "valid_gap_start_min",
            "valid_gap_start_max",
        ):
            strict_int(getattr(self, name), name)
        if self.first_step < 0 or self.stop_step < self.first_step:
            raise ValueError("split boundaries must be nonnegative and ordered")


@dataclass(frozen=True, slots=True)
class IndoorProfile:
    """Pinned UCI indoor observations and their single chronological split."""

    dataset_id: int
    member_name: str
    member_bytes: int
    member_sha256: str
    archive_sha256: str
    citation: str
    article_doi: str
    license_uri: str
    transformation_notes: tuple[str, ...]
    nominal_interval_seconds: int
    timezone: str
    first_timestamp: str
    last_timestamp: str
    source_row_start: int
    source_row_stop: int
    rows: tuple[SensorRow, ...]
    assignments: tuple[SplitAssignment, ...]


@dataclass(frozen=True, slots=True)
class ModelFeatures:
    """Only contemporaneous observed neighbors and pre-gap target context."""

    neighbors: tuple[float | None, ...]
    preceding_t4_c: float | None
    elapsed_steps: int | None

    def __post_init__(self) -> None:
        if not isinstance(self.neighbors, tuple) or len(self.neighbors) != 14:
            raise ValueError("neighbors must be an immutable 14-value tuple")
        if self.elapsed_steps is not None:
            strict_int(self.elapsed_steps, "elapsed_steps")
            if self.elapsed_steps < 1:
                raise ValueError("elapsed_steps must be positive or None")


@dataclass(frozen=True, slots=True)
class MaskedExample:
    """Model features, separate T4 labels, and explicit label availability."""

    features: tuple[ModelFeatures, ...]
    targets: tuple[float | None, ...]
    label_available: tuple[bool, ...]
    masked_channels: tuple[str, ...]
    split: str
    gap_steps: int

    def __post_init__(self) -> None:
        if not all(
            isinstance(value, tuple)
            for value in (
                self.features,
                self.targets,
                self.label_available,
                self.masked_channels,
            )
        ):
            raise TypeError("masked example collections must be immutable tuples")
        if len(self.features) != self.gap_steps or len(self.targets) != self.gap_steps:
            raise ValueError("masked example arrays must match gap_steps")
        if len(self.label_available) != self.gap_steps:
            raise ValueError("label availability must match gap_steps")
        if self.masked_channels != ("T4", "RH_4"):
            raise ValueError("v1 masks exactly T4 and RH_4")
        if any(
            available != (target is not None)
            for target, available in zip(
                self.targets, self.label_available, strict=True
            )
        ):
            raise ValueError("label availability must match target presence")
