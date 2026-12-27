"""Pure task contract, synthetic generator, split rules, masking and CSV boundary.

The functions accept bounded in-memory values only. Dataset-derived channels
and simulator internals stay outside `ModelFeatures`; labels are a separate
view, and every split assignment is supplied or computed explicitly.
"""

from __future__ import annotations

import hashlib
import json
import math
import re

from coding_adventures_test_bootstrap.prng import SplitMix64
from csv_parser import parse_csv

from sensor_gap_task.models import (
    HUMIDITY_CHANNELS,
    ROOM_COUNT,
    TEMPERATURE_CHANNELS,
    Fixture,
    GeneratorConfig,
    HeatPulse,
    MaskedExample,
    ModelFeatures,
    SensorRow,
    SplitAssignment,
    TaskManifest,
    strict_int,
    valid_series_id,
)

GENERATOR_VERSION = 1
FEATURE_NAMES = (
    "T1",
    "T2",
    "T3",
    "T5",
    "T7",
    "T8",
    "T9",
    "RH_1",
    "RH_2",
    "RH_3",
    "RH_5",
    "RH_7",
    "RH_8",
    "RH_9",
)
CSV_HEADER = ("series_id", "step", *TEMPERATURE_CHANNELS, *HUMIDITY_CHANNELS)
GAP_STEPS = (3, 12, 36)
PURGE_STEPS = 36
LIMITS = (
    ("max_rows", 10_000),
    ("max_csv_bytes", 2_097_152),
    ("max_series", 5),
    ("max_rows_per_series", 2_000),
    ("max_event_records", 100_000),
    ("max_event_step_applications", 100_000),
)
MAX_ROWS = dict(LIMITS)["max_rows"]
MAX_CSV_BYTES = dict(LIMITS)["max_csv_bytes"]
MAX_SERIES = dict(LIMITS)["max_series"]
MAX_ROWS_PER_SERIES = dict(LIMITS)["max_rows_per_series"]
MAX_EVENT_RECORDS = dict(LIMITS)["max_event_records"]
MAX_EVENT_APPLICATIONS = dict(LIMITS)["max_event_step_applications"]
_STEP_PATTERN = re.compile(r"(?:0|[1-9][0-9]*)\Z")
_DECIMAL_PATTERN = re.compile(
    r"[+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?\Z"
)


def _canonical_manifest() -> TaskManifest:
    units = (
        ("series_id", "identifier"),
        ("step", "zero-based 10-minute step"),
        *((name, "degrees Celsius") for name in TEMPERATURE_CHANNELS),
        *((name, "percent relative humidity") for name in HUMIDITY_CHANNELS),
    )
    return TaskManifest(
        version=1,
        header=CSV_HEADER,
        units=units,
        feature_names=FEATURE_NAMES,
        gap_steps=GAP_STEPS,
        split_mode=("chronological", "whole-series synthetic"),
        purge_steps=PURGE_STEPS,
        limits=LIMITS,
    )


_MANIFEST = _canonical_manifest()


def _validate_manifest(manifest: object) -> TaskManifest:
    """Reject a forged profile that widens channels, horizons or limits."""
    if not isinstance(manifest, TaskManifest):
        raise TypeError("manifest must be a TaskManifest")
    if manifest != _MANIFEST:
        raise ValueError("manifest differs from the frozen sensor-gap v1 contract")
    return manifest


def task_manifest() -> TaskManifest:
    """Return the immutable canonical v1 schema and bounded task profile."""
    return _MANIFEST


def _validate_config(config: object) -> GeneratorConfig:
    if not isinstance(config, GeneratorConfig):
        raise TypeError("config must be a GeneratorConfig")
    if len(config.pulses) + len(config.dropout_events) > MAX_EVENT_RECORDS:
        raise ValueError("event record limit exceeded")
    expanded_events = sum(
        event.duration_steps for event in config.pulses + config.dropout_events
    )
    if expanded_events > MAX_EVENT_APPLICATIONS:
        raise ValueError("expanded event-step application limit exceeded")
    return config


def _trunc0(numerator: int, denominator: int) -> int:
    magnitude = abs(numerator) // denominator
    return -magnitude if numerator < 0 else magnitude


def _outdoor_cycle(step: int) -> int:
    return 6_000 - (12_000 * abs(step % 144 - 72) // 72)


def _pulse_amount(pulses: tuple[HeatPulse, ...], room: int, step: int) -> int:
    return sum(
        pulse.magnitude_millicelsius
        for pulse in pulses
        if pulse.room == room
        and pulse.start_step <= step < pulse.start_step + pulse.duration_steps
    )


def _noise(rng: SplitMix64, amplitude: int) -> int:
    return rng.bounded(2 * amplitude + 1) - amplitude


def _building_parameters(config: GeneratorConfig) -> tuple[object, ...]:
    return (
        config.temperature_offsets_millicelsius,
        config.humidity_offsets_millipercent,
        config.noise_millicelsius,
        GENERATOR_VERSION,
    )


def _config_parameters(config: GeneratorConfig) -> tuple[object, ...]:
    return (
        config.temperature_offsets_millicelsius,
        config.humidity_offsets_millipercent,
        config.noise_millicelsius,
        tuple(
            (
                pulse.room,
                pulse.start_step,
                pulse.duration_steps,
                pulse.magnitude_millicelsius,
            )
            for pulse in config.pulses
        ),
        tuple(
            (event.channel, event.start_step, event.duration_steps)
            for event in config.dropout_events
        ),
        config.t4_outage_threshold_millicelsius,
        config.rows_per_series,
    )


def _row_json(row: SensorRow) -> tuple[object, ...]:
    return (row.series_id, row.step, row.temperatures_c, row.humidities_percent)


def _source_id(
    series_id: str,
    seed: int,
    parameters: tuple[object, ...],
    truth_rows: tuple[SensorRow, ...],
    missingness: tuple[tuple[int, str], ...],
) -> str:
    payload = json.dumps(
        (
            GENERATOR_VERSION,
            series_id,
            seed,
            parameters,
            tuple(_row_json(row) for row in truth_rows),
            missingness,
        ),
        ensure_ascii=True,
        separators=(",", ":"),
    ).encode("ascii")
    return "synthetic-v1:sha256:" + hashlib.sha256(payload).hexdigest()


def generate_fixture(config: GeneratorConfig) -> Fixture:
    """Generate one deterministic series and its separate latent truth view."""
    checked = _validate_config(config)
    temperature_base = tuple(
        20_000 + offset for offset in checked.temperature_offsets_millicelsius
    )
    pulse_steps = [
        [
            _pulse_amount(checked.pulses, room, step)
            for step in range(checked.rows_per_series)
        ]
        for room in range(ROOM_COUNT)
    ]
    dropout_steps = {
        (event.channel, step)
        for event in checked.dropout_events
        for step in range(
            event.start_step,
            min(event.start_step + event.duration_steps, checked.rows_per_series),
        )
    }
    rng = SplitMix64(checked.seed)
    prior_temperatures: tuple[int, ...] | None = None
    truth_rows: list[SensorRow] = []
    observed_rows: list[SensorRow] = []
    missingness: set[tuple[int, str]] = set()

    for step in range(checked.rows_per_series):
        current_temperatures: list[int] = []
        current_humidities: list[int] = []
        for room in range(ROOM_COUNT):
            if prior_temperatures is None:
                temperature = (
                    temperature_base[room]
                    + pulse_steps[room][step]
                    + _noise(rng, checked.noise_millicelsius)
                )
            else:
                neighbor = (room + 1) % ROOM_COUNT
                temperature = (
                    temperature_base[room]
                    + _trunc0(
                        3 * (prior_temperatures[room] - temperature_base[room]), 4
                    )
                    + _trunc0(
                        prior_temperatures[neighbor] - temperature_base[neighbor], 8
                    )
                    + _trunc0(_outdoor_cycle(step), 8)
                    + pulse_steps[room][step]
                    + _noise(rng, checked.noise_millicelsius)
                )
            humidity = min(
                100_000,
                max(
                    0,
                    50_000
                    + checked.humidity_offsets_millipercent[room]
                    - _trunc0(temperature - temperature_base[room], 2)
                    + _noise(rng, checked.noise_millicelsius),
                ),
            )
            current_temperatures.append(temperature)
            current_humidities.append(humidity)
        prior_temperatures = tuple(current_temperatures)

        temperature_values = tuple(value / 1_000 for value in current_temperatures)
        humidity_values = tuple(value / 1_000 for value in current_humidities)
        truth = SensorRow(checked.series_id, step, temperature_values, humidity_values)
        truth_rows.append(truth)
        hidden_by_temperature = (
            checked.t4_outage_threshold_millicelsius is not None
            and current_temperatures[3] >= checked.t4_outage_threshold_millicelsius
        )
        observed_temperatures = list(temperature_values)
        observed_humidities = list(humidity_values)
        for room, channel in enumerate(TEMPERATURE_CHANNELS):
            if (channel, step) in dropout_steps:
                observed_temperatures[room] = None
                missingness.add((step, channel))
        for room, channel in enumerate(HUMIDITY_CHANNELS):
            if (channel, step) in dropout_steps:
                observed_humidities[room] = None
                missingness.add((step, channel))
        if hidden_by_temperature:
            observed_temperatures[3] = None
            observed_humidities[3] = None
            missingness.update(((step, "T4"), (step, "RH_4")))
        observed = SensorRow(
            checked.series_id,
            step,
            tuple(observed_temperatures),
            tuple(observed_humidities),
        )
        observed_rows.append(observed)

    frozen_truth = tuple(truth_rows)
    frozen_missingness = tuple(sorted(missingness))
    params = _config_parameters(checked)
    return Fixture(
        rows=tuple(observed_rows),
        truth_rows=frozen_truth,
        source_id=_source_id(
            checked.series_id, checked.seed, params, frozen_truth, frozen_missingness
        ),
        generator_version=GENERATOR_VERSION,
        series_id=checked.series_id,
        seed=checked.seed,
        building_parameters=_building_parameters(checked),
        parameters=params,
        missingness=frozen_missingness,
    )


def _validate_rows(rows: object, *, max_rows: int = MAX_ROWS) -> tuple[SensorRow, ...]:
    if not isinstance(rows, tuple):
        raise TypeError("rows must be an immutable tuple")
    if not 1 <= len(rows) <= max_rows:
        raise ValueError(f"row count must be in [1, {max_rows}]")
    if any(not isinstance(row, SensorRow) for row in rows):
        raise TypeError("rows must contain SensorRow records")
    series_id = rows[0].series_id
    if any(row.series_id != series_id for row in rows):
        raise ValueError("all rows must belong to one series")
    if any(row.step != index for index, row in enumerate(rows)):
        raise ValueError(
            "rows must be chronologically ordered with contiguous zero-based steps"
        )
    return rows


def _assignment(series_id: str, group: str, first: int, stop: int) -> SplitAssignment:
    return SplitAssignment(
        series_id=series_id,
        group=group,
        first_step=first,
        stop_step=stop,
        valid_gap_start_min=first + PURGE_STEPS,
        valid_gap_start_max=stop - min(GAP_STEPS),
    )


def split_chronologically(
    rows: tuple[SensorRow, ...], manifest: TaskManifest
) -> tuple[SplitAssignment, ...]:
    """Partition a single indexed series 60/20/20 before generating gaps."""
    _validate_manifest(manifest)
    checked = _validate_rows(rows)
    count = len(checked)
    train_stop = (3 * count) // 5
    validation_stop = (4 * count) // 5
    return (
        _assignment(checked[0].series_id, "train", 0, train_stop),
        _assignment(checked[0].series_id, "validation", train_stop, validation_stop),
        _assignment(checked[0].series_id, "test", validation_stop, count),
    )


def _validate_fixture(fixture: object) -> Fixture:
    if not isinstance(fixture, Fixture):
        raise TypeError("synthetic split inputs must be Fixture records")
    valid_series_id(fixture.series_id)
    seed = strict_int(fixture.seed, "fixture seed")
    if not 0 <= seed <= 0xFFFF_FFFF_FFFF_FFFF:
        raise ValueError("fixture seed must be in unsigned 64-bit range")
    rows = _validate_rows(fixture.rows, max_rows=MAX_ROWS_PER_SERIES)
    truths = _validate_rows(fixture.truth_rows, max_rows=MAX_ROWS_PER_SERIES)
    if (
        rows[0].series_id != fixture.series_id
        or truths[0].series_id != fixture.series_id
    ):
        raise ValueError("fixture series id must match observed and truth rows")
    if len(rows) != len(truths):
        raise ValueError("fixture observed and truth row counts must match")
    if fixture.generator_version != GENERATOR_VERSION:
        raise ValueError("unsupported synthetic generator version")
    if not isinstance(fixture.parameters, tuple) or len(fixture.parameters) != 7:
        raise ValueError("fixture parameters are not canonical")
    (
        temp_offsets,
        humidity_offsets,
        noise,
        pulse_parameters,
        dropouts,
        threshold,
        row_count,
    ) = fixture.parameters
    if (
        not isinstance(temp_offsets, tuple)
        or len(temp_offsets) != ROOM_COUNT
        or not isinstance(humidity_offsets, tuple)
        or len(humidity_offsets) != ROOM_COUNT
        or not isinstance(pulse_parameters, tuple)
        or not isinstance(dropouts, tuple)
        or row_count != len(rows)
    ):
        raise ValueError("fixture parameters do not match its series")
    expected_building = (temp_offsets, humidity_offsets, noise, GENERATOR_VERSION)
    if fixture.building_parameters != expected_building:
        raise ValueError("fixture canonical building vector is inconsistent")
    if not isinstance(fixture.missingness, tuple):
        raise TypeError("fixture missingness must be immutable")
    if any(
        not isinstance(item, tuple) or len(item) != 2 for item in fixture.missingness
    ):
        raise ValueError("fixture missingness entries must be (step, channel) tuples")
    if tuple(sorted(set(fixture.missingness))) != fixture.missingness:
        raise ValueError("fixture missingness must be sorted and duplicate-free")
    if not isinstance(fixture.source_id, str) or not fixture.source_id.startswith(
        "synthetic-v1:sha256:"
    ):
        raise ValueError("fixture source identity is not canonical")
    expected_source_id = _source_id(
        fixture.series_id, seed, fixture.parameters, truths, fixture.missingness
    )
    if fixture.source_id != expected_source_id:
        raise ValueError("fixture source identity does not match its content")
    for observed, truth in zip(rows, truths, strict=True):
        for index in range(ROOM_COUNT):
            if (
                observed.temperatures_c[index] is not None
                and observed.temperatures_c[index] != truth.temperatures_c[index]
            ):
                raise ValueError("observed temperature differs from latent truth")
            if (
                observed.humidities_percent[index] is not None
                and observed.humidities_percent[index]
                != truth.humidities_percent[index]
            ):
                raise ValueError("observed humidity differs from latent truth")
    return fixture


def split_synthetic_fixtures(
    fixtures: tuple[Fixture, ...], manifest: TaskManifest
) -> tuple[SplitAssignment, ...]:
    """Assign five explicit whole series after checking seed and building holdouts."""
    _validate_manifest(manifest)
    if not isinstance(fixtures, tuple):
        raise TypeError("fixtures must be an immutable tuple")
    if len(fixtures) != MAX_SERIES:
        raise ValueError(f"exactly {MAX_SERIES} explicit fixtures are required")
    checked = tuple(_validate_fixture(fixture) for fixture in fixtures)
    ordered = tuple(sorted(checked, key=lambda fixture: fixture.series_id))
    if len({fixture.series_id for fixture in ordered}) != MAX_SERIES:
        raise ValueError("synthetic series ids must be unique")
    if len({fixture.seed for fixture in ordered}) != MAX_SERIES:
        raise ValueError("synthetic seeds must be disjoint across held-out series")
    if len({fixture.building_parameters for fixture in ordered}) != MAX_SERIES:
        raise ValueError("complete building parameter vectors must be disjoint")
    groups = ("train", "train", "train", "validation", "test")
    return tuple(
        _assignment(fixture.series_id, group, 0, len(fixture.rows))
        for fixture, group in zip(ordered, groups, strict=True)
    )


def _validate_assignment(
    rows: tuple[SensorRow, ...], start: int, steps: int, assignment: object
) -> SplitAssignment:
    if not isinstance(assignment, SplitAssignment):
        raise TypeError("split must be a SplitAssignment")
    if assignment.series_id != rows[0].series_id:
        raise ValueError("split series id does not match input rows")
    if assignment.group not in ("train", "validation", "test"):
        raise ValueError("split group is not recognized")
    if not 0 <= assignment.first_step < assignment.stop_step <= len(rows):
        raise ValueError("split boundaries are outside the supplied series")
    if any(row.series_id != assignment.series_id for row in rows):
        raise ValueError("every row must match the explicit split series id")
    if assignment.valid_gap_start_min != assignment.first_step + PURGE_STEPS:
        raise ValueError("split context purge is not canonical")
    if assignment.valid_gap_start_max != assignment.stop_step - min(GAP_STEPS):
        raise ValueError("split shortest-gap boundary is not canonical")
    if start < assignment.valid_gap_start_min:
        raise ValueError("gap start crosses the purged lookback context")
    if start < assignment.first_step or start + steps > assignment.stop_step:
        raise ValueError("gap target interval crosses its assigned split")
    if start < 0 or start + steps > len(rows):
        raise ValueError("gap target interval is outside supplied rows")
    return assignment


def mask_gap(
    rows: tuple[SensorRow, ...],
    start: int,
    steps: int,
    manifest: TaskManifest,
    split: SplitAssignment,
    truth_rows: tuple[SensorRow, ...] | None = None,
) -> MaskedExample:
    """Hide T4/RH4, expose per-step neighbors and keep T4 labels separate."""
    _validate_manifest(manifest)
    checked = _validate_rows(rows)
    start = strict_int(start, "start")
    steps = strict_int(steps, "steps")
    if steps not in GAP_STEPS:
        raise ValueError("steps must be one of the versioned gaps (3, 12, 36)")
    assignment = _validate_assignment(checked, start, steps, split)
    if truth_rows is None:
        label_rows = checked
    else:
        label_rows = _validate_rows(truth_rows, max_rows=MAX_ROWS_PER_SERIES)
        if len(label_rows) != len(checked):
            raise ValueError("truth_rows must align one-for-one with observed rows")
        if label_rows[0].series_id != assignment.series_id:
            raise ValueError("truth_rows must match the assigned series")
        if any(
            left.step != right.step
            for left, right in zip(checked, label_rows, strict=True)
        ):
            raise ValueError("truth_rows steps must align with observed rows")
    preceding_index = next(
        (
            index
            for index in range(
                start - 1, max(assignment.first_step - 1, start - PURGE_STEPS - 1), -1
            )
            if checked[index].temperatures_c[3] is not None
        ),
        None,
    )
    preceding_t4 = (
        checked[preceding_index].temperatures_c[3]
        if preceding_index is not None
        else None
    )
    features: list[ModelFeatures] = []
    targets: list[float | None] = []
    label_available: list[bool] = []
    for step in range(start, start + steps):
        row = checked[step]
        neighbor_values = (
            row.temperatures_c[0],
            row.temperatures_c[1],
            row.temperatures_c[2],
            row.temperatures_c[4],
            row.temperatures_c[6],
            row.temperatures_c[7],
            row.temperatures_c[8],
            row.humidities_percent[0],
            row.humidities_percent[1],
            row.humidities_percent[2],
            row.humidities_percent[4],
            row.humidities_percent[6],
            row.humidities_percent[7],
            row.humidities_percent[8],
        )
        elapsed = step - preceding_index if preceding_index is not None else None
        features.append(ModelFeatures(neighbor_values, preceding_t4, elapsed))
        target = label_rows[step].temperatures_c[3]
        targets.append(target)
        label_available.append(target is not None)
    return MaskedExample(
        features=tuple(features),
        targets=tuple(targets),
        label_available=tuple(label_available),
        masked_channels=("T4", "RH_4"),
        split=assignment.group,
        gap_steps=steps,
    )


def _parse_decimal(value: str, field: str, low: float, high: float) -> float | None:
    if value == "":
        return None
    if _DECIMAL_PATTERN.fullmatch(value) is None:
        raise ValueError(f"{field} must use the task's bounded decimal syntax")
    try:
        parsed = float(value)
    except ValueError as error:
        raise ValueError(f"{field} must be a decimal number or empty") from error
    if not math.isfinite(parsed) or not low <= parsed <= high:
        raise ValueError(f"{field} must be finite and in [{low}, {high}]")
    return parsed


def parse_fixture_csv(text: str, manifest: TaskManifest) -> tuple[SensorRow, ...]:
    """Parse bounded caller text with csv-parser, then validate task-visible fields."""
    _validate_manifest(manifest)
    if not isinstance(text, str):
        raise TypeError("CSV input must be text")
    try:
        encoded_size = len(text.encode("utf-8"))
    except UnicodeEncodeError as error:
        raise ValueError("CSV input must be valid UTF-8 text") from error
    if encoded_size > MAX_CSV_BYTES:
        raise ValueError(f"CSV bytes exceed {MAX_CSV_BYTES}")
    line_breaks = sum(
        character == "\n"
        or (character == "\r" and (index + 1 == len(text) or text[index + 1] != "\n"))
        for index, character in enumerate(text)
    )
    if line_breaks > MAX_ROWS:
        raise ValueError(f"CSV row separators exceed the bounded row limit {MAX_ROWS}")
    parsed = parse_csv(text)
    if not parsed:
        raise ValueError("CSV must include the exact header and at least one row")
    if tuple(parsed[0].keys()) != manifest.header:
        raise ValueError("CSV header must exactly match the frozen v1 order")
    if len(parsed) > MAX_ROWS:
        raise ValueError(f"CSV rows exceed {MAX_ROWS}")
    result: list[SensorRow] = []
    for index, item in enumerate(parsed):
        series_id = valid_series_id(item["series_id"])
        step_text = item["step"]
        if _STEP_PATTERN.fullmatch(step_text) is None:
            raise ValueError("step must be a nonnegative zero-based integer")
        step = int(step_text)
        temperatures = tuple(
            _parse_decimal(item[name], name, -50.0, 60.0)
            for name in TEMPERATURE_CHANNELS
        )
        humidities = tuple(
            _parse_decimal(item[name], name, 0.0, 100.0) for name in HUMIDITY_CHANNELS
        )
        result.append(SensorRow(series_id, step, temperatures, humidities))
        if index + 1 > MAX_ROWS:
            raise ValueError(f"CSV rows exceed {MAX_ROWS}")
    frozen = tuple(result)
    _validate_rows(frozen)
    return frozen
