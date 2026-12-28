"""Measure a shared validation gap using frozen UCI validation selections.

The comparison owns the UCI mask, scaler, trainer and checkpoint format.
This consumer measures the selected methods on that same feature contract.
"""

from __future__ import annotations

import hashlib
import json
import math
import struct
from collections.abc import Callable, Sequence
from dataclasses import dataclass, replace
from statistics import median

from sensor_gap_baseline import FeatureScaler, project_gap, transform
from sensor_gap_baseline.core import _predict, _validate_call
from sensor_gap_comparison import CandidatePlan, train_candidate
from sensor_gap_comparison.uci import (
    _real_work,
    _restore_final,
    _scale_training_arm,
    _train_data,
    _training_digest,
)
from sensor_gap_task import (
    MaskedExample,
    SensorRow,
    SplitAssignment,
    mask_gap,
    task_manifest,
)
from sensor_gap_task.core import _assignment, _parse_uci374_indoor_rows

from sensor_gap_bench.measure import GapLane, Vector, paired_gap_latency
from sensor_gap_bench.panel import _Factory, _Projector

_MEMBER_BYTES = 11_979_363
_MEMBER_SHA256 = "2820bf712ad0275cb18b85a05250926100d8e65ebb9f4d2d016ca91ea152a25d"
_PREFIX_BYTES = 4_195_802
_PREFIX_SHA256 = "461f6ea45e387a560c4aba02bc56dbf1d441b260052e5d0eddba9af9113a98ef"
_TRAIN_STOP = 5184
_VALIDATION_STOP = 6912
_SERIES = "uci374-indoor-v1"
_GAP_START = 5328
_GAP_LENGTH = 36
_SEED = 7

# The previously independently replayed #23806 comparison selected these
# specimens using its validation table, not the held-out period. Lock the
# train rows and final checkpoint as well as the method names.
_VALIDATION_REPORT_SHA256 = (
    "678a80f98807f4a348418fc14ea69211ea5d13401c93d5073b53a8f7a2aa3e4c"
)
_TRAIN_SHA256 = "42353663aa6ab1372713d76ac334577053aaf0474cc1533bf9e454735c148e04"
_CHECKPOINT_SHA256 = "97d1a6325c4cb1b3bb7a2ee229cb2ce9d8ab390ae6a6e133ab3560c3d570a118"
_PLAN = CandidatePlan("native", "tanh4", (8, 4, 1), ("tanh", "linear"), 41, (7, 17, 27))

type _FeatureRows = tuple[tuple[float, ...], ...]
type _Context = tuple[float, tuple[float | None, ...]]


@dataclass(frozen=True, slots=True)
class _Rows:
    rows: tuple[SensorRow, ...]


@dataclass(frozen=True, slots=True)
class _Path[T]:
    prepare: Callable[[], T]
    vector: Callable[[T], Vector]
    predict: Callable[[T], Vector]
    oracle: Callable[[T], Vector]


@dataclass(frozen=True, slots=True)
class _Prepared:
    scaler: FeatureScaler
    training_features: _FeatureRows
    training_residuals: Vector
    assignment: SplitAssignment
    anchor: SensorRow
    example: MaskedExample


def _member_prefix(member: bytes) -> str:
    if type(member) is not bytes:
        raise TypeError("UCI member must be immutable bytes")
    if (
        len(member) != _MEMBER_BYTES
        or hashlib.sha256(member).hexdigest() != _MEMBER_SHA256
    ):
        raise ValueError("UCI member must match the pinned canonical source")
    # The raw digest authenticates the whole file. Deserialization is confined
    # to the byte extent ending after the last validation record.
    return member[:_PREFIX_BYTES].decode("utf-8")


def _checked_clock(clock: Callable[[], int]) -> Callable[[], int]:
    previous = 0

    def observe() -> int:
        nonlocal previous
        current = clock()
        if type(current) is not int or current < previous:
            raise ValueError("invalid or regressing workload clock")
        previous = current
        return current

    return observe


def _timed[T](operation: Callable[[], T], clock: Callable[[], int]) -> tuple[T, int]:
    started = clock()
    value = operation()
    elapsed = clock() - started
    if elapsed <= 0:
        raise ValueError("workload stage must have a positive duration")
    return value, elapsed


def _vector_sha256(values: Vector) -> str:
    return hashlib.sha256(struct.pack(f"<{len(values)}d", *values)).hexdigest()


def _neighborhood_vector(
    neighbors: Sequence[Sequence[float | None]], context: _Context
) -> Vector:
    """An independent scalar median oracle for the observed temperatures."""
    anchor, anchor_neighbors = context
    predictions = []
    for current in neighbors:
        changes = [
            value - previous
            for value, previous in zip(
                current[: len(anchor_neighbors)], anchor_neighbors, strict=True
            )
            if value is not None and previous is not None
        ]
        predictions.append(anchor + median(changes) if changes else anchor)
    return tuple(predictions)


def _candidate_vector(
    rows: _FeatureRows, anchor: float, layers: Sequence[dict]
) -> Vector:
    """Check the checkpoint computations with a scalar dot-product oracle."""
    hidden_layer, output_layer = layers
    predictions = []
    for row in rows:
        hidden = [
            math.tanh(
                math.fsum(
                    value * weights[index]
                    for value, weights in zip(row, hidden_layer["weights"], strict=True)
                )
                + bias
            )
            for index, bias in enumerate(hidden_layer["biases"])
        ]
        residual = (
            math.fsum(
                value * weights[0]
                for value, weights in zip(hidden, output_layer["weights"], strict=True)
            )
            + output_layer["biases"][0]
        )
        predictions.append(anchor + residual)
    return tuple(predictions)


def _require_oracle(observed: Vector, expected: Vector) -> None:
    # Independent dot products can round differently from the Matrix path.
    # Warm observations still require an exact match to the checked first one.
    if len(observed) != len(expected) or not all(
        math.isclose(actual, wanted, rel_tol=0, abs_tol=1e-12)
        for actual, wanted in zip(observed, expected, strict=True)
    ):
        raise ValueError("validation prediction differs from independent scalar oracle")


def _compare_paths[B, C](
    baseline: _Path[B],
    candidate: _Path[C],
    *,
    clock: Callable[[], int],
) -> tuple[dict[str, int], dict, dict[str, Vector]]:
    baseline_prepared = baseline.prepare()
    candidate_prepared = candidate.prepare()
    baseline_first, baseline_ns = _timed(
        lambda: baseline.predict(baseline_prepared), clock
    )
    candidate_first, candidate_ns = _timed(
        lambda: candidate.predict(candidate_prepared), clock
    )
    _require_oracle(baseline_first, baseline.oracle(baseline_prepared))
    _require_oracle(candidate_first, candidate.oracle(candidate_prepared))

    vectors = {
        "baseline_preprocessed": baseline.vector(baseline_prepared),
        "candidate_preprocessed": candidate.vector(candidate_prepared),
        "baseline_predictions": baseline_first,
        "candidate_predictions": candidate_first,
    }
    timings = {
        "preprocessing": paired_gap_latency(
            GapLane(
                lambda: baseline.vector(baseline.prepare()),
                vectors["baseline_preprocessed"],
            ),
            GapLane(
                lambda: candidate.vector(candidate.prepare()),
                vectors["candidate_preprocessed"],
            ),
            clock=clock,
        ),
        "prediction": paired_gap_latency(
            GapLane(lambda: baseline.predict(baseline_prepared), baseline_first),
            GapLane(lambda: candidate.predict(candidate_prepared), candidate_first),
            clock=clock,
        ),
        "end_to_end": paired_gap_latency(
            GapLane(lambda: baseline.predict(baseline.prepare()), baseline_first),
            GapLane(lambda: candidate.predict(candidate.prepare()), candidate_first),
            clock=clock,
        ),
    }
    return {"baseline": baseline_ns, "candidate": candidate_ns}, timings, vectors


def _prepare_rows(
    rows: tuple[SensorRow, ...],
    *,
    expected_training_sha256: str,
) -> _Prepared:
    train_assignment = _assignment(_SERIES, "train", 0, _TRAIN_STOP)
    validation_assignment = _assignment(
        _SERIES, "validation", _TRAIN_STOP, _VALIDATION_STOP
    )
    projector = _Projector()
    train = _real_work(_Rows(rows), "train", {"train": train_assignment}, projector)
    if _training_digest(train) != expected_training_sha256:
        raise ValueError("training work differs from locked validation profile")
    scaler, scaled = _scale_training_arm("real", train, projector)
    features, residuals = _train_data(train, scaled)

    # Remove validation T4 and RH4 before even building the mask. The
    # preparation and measured paths cannot observe the target values.
    anchor = rows[_GAP_START - 1]
    masked = tuple(
        replace(
            row,
            temperatures_c=(*row.temperatures_c[:3], None, *row.temperatures_c[4:]),
            humidities_percent=(
                *row.humidities_percent[:3],
                None,
                *row.humidities_percent[4:],
            ),
        )
        for row in rows[_GAP_START : _GAP_START + _GAP_LENGTH]
    )
    observed = rows[:_GAP_START] + masked + rows[_GAP_START + _GAP_LENGTH :]
    example = mask_gap(
        observed, _GAP_START, _GAP_LENGTH, task_manifest(), validation_assignment
    )
    return _Prepared(
        scaler, features, residuals, validation_assignment, anchor, example
    )


def _measure_prepared(
    prepared: _Prepared,
    *,
    expected_checkpoint_sha256: str,
    clock: Callable[[], int],
) -> dict:
    scaler = prepared.scaler
    features = prepared.training_features
    labels = prepared.training_residuals
    assignment = prepared.assignment
    anchor = prepared.anchor
    example = prepared.example
    attempt, fit_ns = _timed(
        lambda: train_candidate(
            _PLAN, _SEED, features, labels, candidate_factory=_Factory()
        ),
        clock,
    )
    checkpoint = attempt.checkpoints[-1] if attempt.checkpoints else None
    if (
        checkpoint is None
        or checkpoint.step != 256
        or checkpoint.sha256 != expected_checkpoint_sha256
    ):
        raise ValueError("final checkpoint differs from locked validation specimen")
    model, restore_ns = _timed(lambda: _restore_final(attempt, _PLAN), clock)
    layers = json.loads(checkpoint.document_json)["layers"]

    call = dict(
        series_id=_SERIES,
        gap_start_step=_GAP_START,
        assignment=assignment,
        anchor=anchor,
    )
    neighbor_inputs = tuple(feature.neighbors for feature in example.features)
    anchor_t4 = anchor.temperatures_c[3]
    if anchor_t4 is None:
        raise ValueError("fixed validation gap has no T4 anchor")

    def prepare_baseline() -> _Context:
        _, preceding, _, neighbors = _validate_call(example, **call)
        if preceding is None or neighbors is None:
            raise ValueError("fixed simple method is missing observed context")
        return preceding, neighbors

    def baseline_vector(context: _Context) -> Vector:
        preceding, neighbors = context
        # The pinned member supplies all observed anchor temperatures.
        if any(value is None for value in neighbors):
            raise ValueError("fixed simple method has an incomplete anchor")
        return (preceding, *(float(value) for value in neighbors))

    def predict_baseline(context: _Context) -> Vector:
        preceding, neighbors = context
        return tuple(
            float(row[1]) for row in _predict(example.features, preceding, neighbors)
        )

    def prepare_candidate() -> _FeatureRows:
        scaled_gap = transform(project_gap(example, **call), scaler)
        return tuple(row for row in scaled_gap.rows if row is not None)

    def predict_candidate(values: _FeatureRows) -> Vector:
        return tuple(
            anchor_t4 + row[0] for row in model.predict([list(row) for row in values])
        )

    baseline = _Path(
        prepare_baseline,
        baseline_vector,
        predict_baseline,
        lambda context: _neighborhood_vector(neighbor_inputs, context),
    )
    candidate = _Path(
        prepare_candidate,
        lambda values: tuple(cell for row in values for cell in row),
        predict_candidate,
        lambda values: _candidate_vector(values, anchor_t4, layers),
    )
    first_by_lane, timings, vectors = _compare_paths(baseline, candidate, clock=clock)
    return {
        "fit_ns": fit_ns,
        "restore_ns": restore_ns,
        "first_inference_ns": sum(first_by_lane.values()),
        "first_inference_by_lane_ns": first_by_lane,
        "warm_lanes": timings,
        "workload": {
            "role": "validation",
            "row_start": _GAP_START,
            "row_stop": _GAP_START + _GAP_LENGTH,
            "anchor_step": anchor.step,
            "simple": "neighbor-change",
            "candidate": "tanh4",
            "candidate_arm": "real",
            "seed": _SEED,
            "training_rows": len(features),
            "training_updates": attempt.completed_updates,
            "training_matrix_macs": attempt.matrix_macs_upper,
        },
        "sizes": {
            "baseline_preprocessing_numeric_payload_bytes": len(
                vectors["baseline_preprocessed"]
            )
            * 8,
            "candidate_preprocessing_numeric_payload_bytes": len(
                vectors["candidate_preprocessed"]
            )
            * 8,
            "scaler_numeric_payload_bytes": 8
            * (len(scaler.means) + len(scaler.scales)),
            "model_parameter_numeric_payload_bytes": attempt.parameter_payload_bytes,
            "final_checkpoint_encoded_bytes": checkpoint.canonical_json_bytes,
            "all_checkpoint_encoded_bytes": sum(
                slot.canonical_json_bytes for slot in attempt.checkpoints
            ),
            "runtime_allocation": "Direct-child peak RSS reported by supervisor.",
        },
        "provenance": {
            "final_checkpoint_sha256": checkpoint.sha256,
            "checked_vector_sha256": {
                name: _vector_sha256(value) for name, value in vectors.items()
            },
        },
        "measurement_scope": {
            "preparation": (
                "Source authentication, prefix parsing, training features, scaler "
                "and masked validation inputs."
            ),
            "fit": "One cyclic training attempt with checkpoint capture and parity.",
            "restore": "Validate and restore the final step-256 checkpoint.",
            "first_inference": (
                "First selected-gap prediction on each prepared lane. "
                "Sum excludes independent oracle checks."
            ),
            "preprocessing": (
                "Validate baseline context or project and scale candidate rows, "
                "including ordered output verification."
            ),
            "prediction": (
                "Predict a whole gap from cached preparation, including ordered "
                "output verification."
            ),
            "end_to_end": (
                "Prepare and predict a masked gap with ordered output verification. "
                "Excludes CSV parsing, masking and training."
            ),
        },
    }


def measure_workload(member: bytes, *, clock: Callable[[], int]) -> dict:
    """Fit once, restore, and compare the two locks on one label-free gap."""
    clock = _checked_clock(clock)

    def authenticate_and_prepare() -> _Prepared:
        rows = _parse_uci374_indoor_rows(
            _member_prefix(member), row_limit=_VALIDATION_STOP
        )
        return _prepare_rows(rows, expected_training_sha256=_TRAIN_SHA256)

    prepared, preparation_ns = _timed(authenticate_and_prepare, clock)
    report = _measure_prepared(
        prepared,
        expected_checkpoint_sha256=_CHECKPOINT_SHA256,
        clock=clock,
    )
    report["preparation_ns"] = preparation_ns
    report["provenance"].update(
        member_sha256=_MEMBER_SHA256,
        member_bytes=_MEMBER_BYTES,
        parsed_prefix_sha256=_PREFIX_SHA256,
        parsed_prefix_bytes=_PREFIX_BYTES,
        parsed_row_stop=_VALIDATION_STOP,
        validation_lock_report_sha256=_VALIDATION_REPORT_SHA256,
        training_records_sha256=_TRAIN_SHA256,
    )
    return report
