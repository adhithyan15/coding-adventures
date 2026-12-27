"""Pure task contract, fixture tools and the pinned UCI indoor CSV boundary.

The functions accept bounded in-memory values only. Dataset-derived channels
and simulator internals stay outside `ModelFeatures`; labels are a separate
view, and every split assignment is supplied or computed explicitly.
"""

from __future__ import annotations

import hashlib
import json
import math
import re
from datetime import datetime, timedelta

from coding_adventures_test_bootstrap.prng import SplitMix64
from csv_parser import parse_csv

from sensor_gap_task.models import (
    HUMIDITY_CHANNELS,
    ROOM_COUNT,
    TEMPERATURE_CHANNELS,
    DropoutEvent,
    Fixture,
    GeneratorConfig,
    HeatPulse,
    IndoorProfile,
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
    ("max_generated_channel_cells", 200_000),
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
_UCI_DATE_PATTERN = re.compile(
    r"[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2}:[0-9]{2}\Z"
)
_UCI_HEADER = (
    "date",
    "Appliances",
    "lights",
    "T1",
    "RH_1",
    "T2",
    "RH_2",
    "T3",
    "RH_3",
    "T4",
    "RH_4",
    "T5",
    "RH_5",
    "T6",
    "RH_6",
    "T7",
    "RH_7",
    "T8",
    "RH_8",
    "T9",
    "RH_9",
    "T_out",
    "Press_mm_hg",
    "RH_out",
    "Windspeed",
    "Visibility",
    "Tdewpoint",
    "rv1",
    "rv2",
)
_UCI_MEMBER_BYTES = 11_979_363
_UCI_MEMBER_SHA256 = "2820bf712ad0275cb18b85a05250926100d8e65ebb9f4d2d016ca91ea152a25d"
_UCI_ARCHIVE_SHA256 = "2fccf354445d886e7917620b0195db1f3e3e34d5a067a93b844694a4c561255a"
_UCI_MAX_BYTES = 16 * 1024 * 1024
_UCI_SOURCE_DATA_ROWS = 19_735
_UCI_PROFILE_ROWS = 8_640
_UCI_FIRST_TIMESTAMP = "2016-01-11 17:00:00"
_UCI_LAST_TIMESTAMP = "2016-03-11 16:50:00"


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


def _pulse_schedule(
    pulses: tuple[HeatPulse, ...], rows: int
) -> tuple[tuple[tuple[int, ...], ...], int]:
    """Scatter pulse deltas in O(total event duration), never cells × events."""
    schedule = [[0] * rows for _ in range(ROOM_COUNT)]
    applications = 0
    for pulse in pulses:
        first = min(pulse.start_step, rows)
        stop = min(pulse.start_step + pulse.duration_steps, rows)
        for step in range(first, stop):
            schedule[pulse.room][step] += pulse.magnitude_millicelsius
            applications += 1
    return tuple(tuple(room_values) for room_values in schedule), applications


def _dropout_schedule(
    events: tuple[DropoutEvent, ...], rows: int
) -> tuple[frozenset[tuple[str, int]], int]:
    """Scatter absent observations with the same finite duration work bound."""
    scheduled: set[tuple[str, int]] = set()
    applications = 0
    for event in events:
        first = min(event.start_step, rows)
        stop = min(event.start_step + event.duration_steps, rows)
        for step in range(first, stop):
            scheduled.add((event.channel, step))
            applications += 1
    return frozenset(scheduled), applications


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
    pulse_steps, _pulse_applications = _pulse_schedule(
        checked.pulses, checked.rows_per_series
    )
    dropout_steps, _dropout_applications = _dropout_schedule(
        checked.dropout_events, checked.rows_per_series
    )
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
    if (
        strict_int(fixture.generator_version, "fixture generator version")
        != GENERATOR_VERSION
    ):
        raise ValueError("unsupported synthetic generator version")
    if len(fixture.missingness) > len(rows) * len(
        TEMPERATURE_CHANNELS + HUMIDITY_CHANNELS
    ):
        raise ValueError("fixture missingness exceeds its row/channel bound")
    if (
        not isinstance(fixture.source_id, str)
        or len(fixture.source_id) != len("synthetic-v1:sha256:") + 64
    ):
        raise ValueError("fixture source identity has an invalid bounded shape")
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
        or isinstance(row_count, bool)
        or not isinstance(row_count, int)
        or row_count != len(rows)
        or len(pulse_parameters) + len(dropouts) > MAX_EVENT_RECORDS
    ):
        raise ValueError("fixture parameters do not match its series")
    if (
        not isinstance(fixture.building_parameters, tuple)
        or len(fixture.building_parameters) != 4
    ):
        raise ValueError("fixture building parameters must be a four-value tuple")
    for entry in fixture.missingness:
        if (
            not isinstance(entry, tuple)
            or len(entry) != 2
            or isinstance(entry[0], bool)
            or not isinstance(entry[0], int)
            or not 0 <= entry[0] < len(rows)
            or entry[1] not in TEMPERATURE_CHANNELS + HUMIDITY_CHANNELS
        ):
            raise ValueError("fixture missingness entry is outside its bounded schema")
    # Constructors validate every scalar and event. Replaying the canonical
    # generator checks consistency; the digest alone is only content identity.
    try:
        if any(
            not isinstance(event, tuple) or len(event) != 4
            for event in pulse_parameters
        ):
            raise ValueError("pulse parameters must be four-value tuples")
        if any(not isinstance(event, tuple) or len(event) != 3 for event in dropouts):
            raise ValueError("dropout parameters must be three-value tuples")
        pulses = tuple(HeatPulse(*event) for event in pulse_parameters)
        dropout_events = tuple(DropoutEvent(*event) for event in dropouts)
        config = GeneratorConfig(
            fixture.series_id,
            seed,
            row_count,
            temp_offsets,
            humidity_offsets,
            pulses,
            noise,
            dropout_events,
            threshold,
        )
    except (TypeError, ValueError) as error:
        raise ValueError("fixture parameters are not valid canonical inputs") from error
    replayed = generate_fixture(config)
    if replayed != fixture:
        raise ValueError("fixture differs from its canonical simulator replay")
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
    event_records = 0
    for fixture in fixtures:
        if (
            isinstance(fixture, Fixture)
            and isinstance(fixture.parameters, tuple)
            and len(fixture.parameters) == 7
        ):
            pulse_params, dropout_params = fixture.parameters[3:5]
            if isinstance(pulse_params, tuple) and isinstance(dropout_params, tuple):
                event_records += len(pulse_params) + len(dropout_params)
    if event_records > MAX_EVENT_RECORDS:
        raise ValueError("combined synthetic fixture event budget exceeded")
    event_applications = 0
    for fixture in fixtures:
        if (
            isinstance(fixture, Fixture)
            and isinstance(fixture.parameters, tuple)
            and len(fixture.parameters) == 7
        ):
            pulse_params, dropout_params = fixture.parameters[3:5]
            if isinstance(pulse_params, tuple) and isinstance(dropout_params, tuple):
                for event in (*pulse_params, *dropout_params):
                    if (
                        isinstance(event, tuple)
                        and len(event) >= 3
                        and isinstance(event[2], int)
                    ):
                        event_applications += event[2]
    if event_applications > MAX_EVENT_APPLICATIONS:
        raise ValueError("combined synthetic fixture event budget exceeded")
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
    if not 0 <= assignment.first_step < assignment.stop_step <= len(rows):
        raise ValueError("split boundaries are outside the supplied series")
    if assignment.valid_gap_start_min != assignment.first_step + PURGE_STEPS:
        raise ValueError("split context purge is not canonical")
    if assignment.valid_gap_start_max != assignment.stop_step - min(GAP_STEPS):
        raise ValueError("split shortest-gap boundary is not canonical")
    if start < assignment.valid_gap_start_min:
        raise ValueError("gap start crosses the purged lookback context")
    if start + steps > assignment.stop_step:
        raise ValueError("gap target interval crosses its assigned split")
    return assignment


def mask_gap(
    rows: tuple[SensorRow, ...],
    start: int,
    steps: int,
    manifest: TaskManifest,
    split: SplitAssignment,
    fixture: Fixture | None = None,
) -> MaskedExample:
    """Hide T4/RH4, expose per-step neighbors and keep T4 labels separate."""
    _validate_manifest(manifest)
    checked = _validate_rows(rows)
    start = strict_int(start, "start")
    steps = strict_int(steps, "steps")
    if steps not in GAP_STEPS:
        raise ValueError("steps must be one of the versioned gaps (3, 12, 36)")
    assignment = _validate_assignment(checked, start, steps, split)
    if fixture is None:
        label_rows = checked
    else:
        validated_fixture = _validate_fixture(fixture)
        if validated_fixture.rows != checked:
            raise ValueError("fixture observed rows must equal input rows")
        label_rows = validated_fixture.truth_rows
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
    parsed = float(value)
    if not math.isfinite(parsed) or not low <= parsed <= high:
        raise ValueError(f"{field} must be finite and in [{low}, {high}]")
    return parsed


def parse_fixture_csv(text: str, manifest: TaskManifest) -> tuple[SensorRow, ...]:
    """Parse bounded caller text with csv-parser, then validate task-visible fields."""
    _validate_manifest(manifest)
    if not isinstance(text, str):
        raise TypeError("CSV input must be text")
    if len(text) > MAX_CSV_BYTES:
        raise ValueError(f"CSV characters exceed {MAX_CSV_BYTES}")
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
    result: list[SensorRow] = []
    for item in parsed:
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
    frozen = tuple(result)
    _validate_rows(frozen)
    return frozen


def _parse_uci374_indoor_rows(
    csv_text: str, *, row_limit: int
) -> tuple[SensorRow, ...]:
    """Parse a bounded source prefix after checking raw record widths.

    `csv-parser` intentionally pads short records and discards extra cells.
    The small state machine below counts fields while respecting quoted text,
    so this source-specific boundary can reject ragged rows before handing the
    same bytes of text to the shared educational parser.
    """
    if type(csv_text) is not str:
        raise TypeError("UCI CSV input must be text")
    if len(csv_text) > _UCI_MAX_BYTES:
        raise ValueError("UCI CSV characters exceed the 16 MiB limit")
    try:
        encoded_size = len(csv_text.encode("utf-8"))
    except UnicodeEncodeError as error:
        raise ValueError("UCI CSV input must be valid UTF-8 text") from error
    if encoded_size > _UCI_MAX_BYTES:
        raise ValueError("UCI CSV bytes exceed the 16 MiB limit")
    strict_int(row_limit, "row_limit")
    if not 1 <= row_limit <= _UCI_PROFILE_ROWS:
        raise ValueError("row_limit must be in [1, 8640]")

    def check_widths(source: str) -> int:
        """Count comma-separated fields without interpreting CSV cell values."""
        records = 0
        fields = 1
        at_field_start = True
        in_quotes = False
        after_quote = False
        index = 0
        while index < len(source):
            character = source[index]
            if in_quotes:
                if character == '"':
                    if index + 1 < len(source) and source[index + 1] == '"':
                        index += 2
                        continue
                    in_quotes = False
                    after_quote = True
                index += 1
                continue
            if after_quote:
                if character == ",":
                    fields += 1
                    at_field_start = True
                    after_quote = False
                elif character in "\r\n":
                    if fields != len(_UCI_HEADER):
                        raise ValueError(
                            "UCI CSV record must contain exactly 29 fields"
                        )
                    records += 1
                    fields = 1
                    at_field_start = True
                    after_quote = False
                    if (
                        character == "\r"
                        and index + 1 < len(source)
                        and source[index + 1] == "\n"
                    ):
                        index += 1
                else:
                    raise ValueError("unexpected text after a quoted UCI CSV field")
                index += 1
                continue
            if character == '"':
                if not at_field_start:
                    raise ValueError("quote must begin a UCI CSV field")
                in_quotes = True
                at_field_start = False
            elif character == ",":
                fields += 1
                at_field_start = True
            elif character in "\r\n":
                if fields != len(_UCI_HEADER):
                    raise ValueError("UCI CSV record must contain exactly 29 fields")
                records += 1
                fields = 1
                at_field_start = True
                if (
                    character == "\r"
                    and index + 1 < len(source)
                    and source[index + 1] == "\n"
                ):
                    index += 1
            else:
                at_field_start = False
            index += 1
        if in_quotes:
            raise ValueError("UCI CSV contains an unclosed quoted field")
        if not at_field_start or after_quote or fields > 1:
            if fields != len(_UCI_HEADER):
                raise ValueError("UCI CSV record must contain exactly 29 fields")
            records += 1
        return records

    record_count = check_widths(csv_text)
    if not 2 <= record_count <= _UCI_SOURCE_DATA_ROWS + 1:
        raise ValueError("UCI CSV source record count is outside its fixed bound")
    parsed = parse_csv(csv_text)
    if len(parsed) != record_count - 1:
        raise ValueError("UCI CSV parser did not preserve the checked record count")
    if not parsed or tuple(parsed[0].keys()) != _UCI_HEADER:
        raise ValueError("UCI CSV header does not match the exact 29-column source")
    if row_limit == _UCI_PROFILE_ROWS and len(parsed) != _UCI_SOURCE_DATA_ROWS:
        raise ValueError("UCI CSV must contain exactly 19,735 source data rows")
    if len(parsed) < row_limit:
        raise ValueError("UCI CSV has fewer rows than the requested profile prefix")

    expected_first = datetime.strptime(_UCI_FIRST_TIMESTAMP, "%Y-%m-%d %H:%M:%S")
    rows: list[SensorRow] = []
    numeric_columns = _UCI_HEADER[1:]
    for step, item in enumerate(parsed):
        timestamp = item["date"]
        if _UCI_DATE_PATTERN.fullmatch(timestamp) is None:
            raise ValueError("UCI timestamps must use YYYY-MM-DD HH:MM:SS")
        try:
            observed_timestamp = datetime.strptime(timestamp, "%Y-%m-%d %H:%M:%S")
        except ValueError as error:
            raise ValueError("UCI timestamp is not a valid calendar time") from error
        expected_timestamp = expected_first + timedelta(seconds=600 * step)
        if observed_timestamp != expected_timestamp:
            raise ValueError("UCI timestamps must follow the nominal 600-second grid")

        values: dict[str, float] = {}
        for column in numeric_columns:
            cell = item[column].strip()
            if _DECIMAL_PATTERN.fullmatch(cell) is None:
                raise ValueError(f"{column} must contain a finite decimal value")
            number = float(cell)
            if not math.isfinite(number):
                raise ValueError(f"{column} must contain a finite decimal value")
            if column in TEMPERATURE_CHANNELS and not -50.0 <= number <= 60.0:
                raise ValueError(f"{column} must be in degrees Celsius [-50, 60]")
            if column in HUMIDITY_CHANNELS and not 0.0 <= number <= 100.0:
                raise ValueError(
                    f"{column} must be in percent relative humidity [0, 100]"
                )
            values[column] = number
        temperatures = tuple(
            None if room == 6 else values[f"T{room}"] for room in range(1, 10)
        )
        humidities = tuple(
            None if room == 6 else values[f"RH_{room}"] for room in range(1, 10)
        )
        if step < row_limit:
            rows.append(SensorRow("uci374-indoor-v1", step, temperatures, humidities))
    return tuple(rows)


def load_uci374_indoor_v1(csv_bytes: bytes) -> IndoorProfile:
    """Load the pinned first 8,640 UCI 374 indoor rows from caller bytes."""
    if type(csv_bytes) is not bytes:
        raise TypeError("UCI CSV input must be immutable bytes")
    if len(csv_bytes) > _UCI_MAX_BYTES:
        raise ValueError("UCI CSV member exceeds the 16 MiB limit")
    if len(csv_bytes) != _UCI_MEMBER_BYTES:
        raise ValueError("UCI CSV member length does not match the pinned source")
    member_sha256 = hashlib.sha256(csv_bytes).hexdigest()
    if member_sha256 != _UCI_MEMBER_SHA256:
        raise ValueError("UCI CSV member digest does not match the pinned source")
    try:
        csv_text = csv_bytes.decode("utf-8")
    except UnicodeDecodeError as error:
        raise ValueError("UCI CSV member must be valid UTF-8") from error
    rows = _parse_uci374_indoor_rows(csv_text, row_limit=_UCI_PROFILE_ROWS)
    if len(rows) != _UCI_PROFILE_ROWS:
        raise ValueError("UCI profile must contain exactly 8,640 sensor rows")
    assignments = split_chronologically(rows, task_manifest())
    return IndoorProfile(
        dataset_id=374,
        member_name="energydata_complete.csv",
        member_bytes=_UCI_MEMBER_BYTES,
        member_sha256=member_sha256,
        archive_sha256=_UCI_ARCHIVE_SHA256,
        citation="Candanedo (2017), UCI DOI 10.24432/C5VC8G",
        article_doi="10.1016/j.enbuild.2017.01.083",
        license_uri="https://creativecommons.org/licenses/by/4.0/",
        transformation_notes=(
            "Canonical CSV member bytes verified before parsing.",
            "Loaded source rows [0, 8640) in original order without rounding.",
            "Excluded outdoor T6 and RH_6 from indoor sensor rows.",
            "Excluded weather, appliance and lights columns from task features.",
            "Source timestamps are naive text; timezone is unknown.",
        ),
        nominal_interval_seconds=600,
        timezone="UNKNOWN",
        first_timestamp=_UCI_FIRST_TIMESTAMP,
        last_timestamp=_UCI_LAST_TIMESTAMP,
        source_row_start=0,
        source_row_stop=_UCI_PROFILE_ROWS,
        rows=rows,
        assignments=assignments,
    )
