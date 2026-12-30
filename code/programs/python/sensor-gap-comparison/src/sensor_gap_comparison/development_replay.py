"""Pure, bounded native inference on verified development windows."""

from __future__ import annotations

import json
import math
from collections.abc import Iterator
from dataclasses import dataclass
from typing import Literal

from neural_framework import DenseNetwork
from sensor_gap_baseline import FeatureScaler, transform
from sensor_gap_task import SensorRow

from sensor_gap_comparison.cases import (
    _MAX_ABSOLUTE_ERROR_C,
    _SEEDS,
    DevelopmentDiagnostic,
    DevelopmentError,
    diagnose_development,
)
from sensor_gap_comparison.development_projection import (
    DevelopmentProjection,
    DevelopmentWindow,
    DevelopmentWindowLabels,
    project_verified_development_prefix,
)
from sensor_gap_comparison.replay_inputs import (
    _SERIES,
    _STEP,
    DevelopmentPrefixIdentity,
    ReplayCheckpoint,
    ReplayInputs,
    ReplayPins,
    admit_replay_inputs,
)

__all__ = ["DevelopmentReplay", "ReplaySeedSummary", "replay_development_prefix"]

_WindowPair = tuple[DevelopmentWindow, DevelopmentWindowLabels]
_ErrorContext = tuple[str, tuple[str, int, int], float, float]
_NativeInputs = tuple[list[list[float]], list[_ErrorContext]]
_FailureStage = Literal["scaler", "prediction", "error-bound"]


@dataclass(frozen=True, slots=True)
class ReplaySeedSummary:
    """Bounded error and participation evidence for one restored model."""

    family: str
    arm: str
    seed: int
    step: int
    train_count: int
    validation_count: int
    train_mae_c: float | None
    validation_mae_c: float | None
    failure_stage: _FailureStage | None


@dataclass(frozen=True, slots=True)
class DevelopmentReplay:
    """An owned development replay's paired diagnostic and native summaries."""

    prefix: DevelopmentPrefixIdentity
    diagnostic: DevelopmentDiagnostic
    learned_seeds: tuple[ReplaySeedSummary, ...]


def _paired_windows(projection: DevelopmentProjection) -> tuple[_WindowPair, ...]:
    pairs = tuple(zip(projection.windows, projection.labels, strict=True))
    if any(
        (window.role, window.start_step, window.gap_steps)
        != (labels.role, labels.start_step, len(labels.values_c))
        for window, labels in pairs
    ):
        raise ValueError("development labels and features have different window keys")
    return pairs


def _require_step_256(model: DenseNetwork) -> None:
    if model.step != _STEP:
        raise RuntimeError(
            "development inference must retain native checkpoint step 256"
        )


def _restore_native_model(record: ReplayCheckpoint) -> DenseNetwork:
    # Admission already checked canonical bounded native JSON and each
    # record's integrity. Restore only after prefix projection also passed.
    model = DenseNetwork.from_checkpoint(json.loads(record.slot.document_json))
    _require_step_256(model)
    return model


def _prepare_native_inputs(
    windows: tuple[_WindowPair, ...], scaler: FeatureScaler
) -> _NativeInputs | None:
    matrix: list[list[float]] = []
    contexts: list[_ErrorContext] = []
    for window, labels in windows:
        try:
            scaled = transform(window.features, scaler)
        except (ValueError, ArithmeticError):
            return None
        for offset, (raw, row, target) in enumerate(
            zip(window.features.rows, scaled.rows, labels.values_c, strict=True)
        ):
            if raw is not None and row is not None:
                matrix.append(list(row))
                contexts.append(
                    (window.role, (_SERIES, window.start_step, offset), raw[0], target)
                )
    return matrix, contexts


def _native_errors(
    model: DenseNetwork, seed: int, prepared: _NativeInputs | None
) -> tuple[tuple[DevelopmentError, ...], _FailureStage | None]:
    if prepared is None:
        return (), "scaler"
    matrix, contexts = prepared
    if not matrix:
        return (), None
    try:
        residuals = model.predict(matrix)
    except (ValueError, ArithmeticError):
        return (), "prediction"
    finally:
        _require_step_256(model)

    errors = []
    for (residual,), (role, key, anchor, target) in zip(
        residuals, contexts, strict=True
    ):
        error = anchor + residual - target
        if not -_MAX_ABSOLUTE_ERROR_C <= error <= _MAX_ABSOLUTE_ERROR_C:
            return (), "error-bound"
        errors.append(DevelopmentError(role, seed, key, error))
    return tuple(errors), None


def _shared_errors(
    windows: tuple[_WindowPair, ...], family: str
) -> tuple[DevelopmentError, ...]:
    errors = []
    for window, labels in windows:
        for offset, (row, target) in enumerate(
            zip(window.features.rows, labels.values_c, strict=True)
        ):
            if row is not None:
                # v1 neighbor-change uses the seven temperature neighbors;
                # the existing projector supplies their median or zero.
                change = row[2] if family == "neighbor-change" else 0.0
                error = row[0] + change - target
                key = (_SERIES, window.start_step, offset)
                errors.extend(
                    DevelopmentError(window.role, seed, key, error) for seed in _SEEDS
                )
    return tuple(errors)


def _role_mean_absolute_error(
    errors: tuple[DevelopmentError, ...], role: str
) -> tuple[int, float | None]:
    count = 0

    def absolute_errors() -> Iterator[float]:
        nonlocal count
        for row in errors:
            if row.role == role:
                count += 1
                yield abs(row.error_c)

    total = math.fsum(absolute_errors())
    return count, total / count if count else None


def _summarize(
    record: ReplayCheckpoint,
    errors: tuple[DevelopmentError, ...],
    failure: _FailureStage | None,
) -> ReplaySeedSummary:
    train_count, train_mae = _role_mean_absolute_error(errors, "train")
    validation_count, validation_mae = _role_mean_absolute_error(errors, "validation")
    return ReplaySeedSummary(
        record.family,
        record.arm,
        record.seed,
        _STEP,
        train_count,
        validation_count,
        train_mae,
        validation_mae,
        failure,
    )


def _ordered_errors(
    errors: list[DevelopmentError], failed: set[int]
) -> tuple[DevelopmentError, ...]:
    return tuple(
        sorted(
            (row for row in errors if row.seed not in failed),
            key=lambda row: (row.role, row.seed, row.key),
        )
    )


def replay_development_prefix(
    rows: tuple[SensorRow, ...], inputs: ReplayInputs, pins: ReplayPins
) -> DevelopmentReplay:
    """Run only admitted fixed-checkpoint inference on development rows."""
    admitted = admit_replay_inputs(inputs, pins)
    projection = project_verified_development_prefix(rows, admitted.pins.prefix)
    windows = _paired_windows(projection)
    simple_family = admitted.inputs.lock.simple_family
    scalers = {record.arm: record.scaler for record in admitted.inputs.scalers}
    candidate: list[DevelopmentError] = []
    simple: list[DevelopmentError] = []
    learned_seeds: list[ReplaySeedSummary] = []
    failed: set[int] = set()
    prepared_arm: str | None = None
    prepared: _NativeInputs | None = None
    for record in admitted.inputs.checkpoints:
        new_arm = record.arm != prepared_arm
        if new_arm:
            # Admission keeps each arm contiguous. Release its scratch
            # before restoring the first model of the next arm.
            prepared = None
        model = _restore_native_model(record)
        if new_arm:
            prepared = _prepare_native_inputs(windows, scalers[record.arm])
            prepared_arm = record.arm
        errors, failure = _native_errors(model, record.seed, prepared)
        del model
        learned_seeds.append(_summarize(record, errors, failure))
        if failure is not None:
            failed.add(record.seed)
        stream = candidate if record.family == "tanh4" else simple
        stream.extend(errors)
        del errors
    del prepared

    if simple_family != "linear":
        simple.extend(_shared_errors(windows, simple_family))

    # A failed linear comparator also makes that candidate seed unpaired,
    # without discarding its standalone error summary.
    diagnostic = diagnose_development(
        _ordered_errors(candidate, failed),
        _ordered_errors(simple, failed),
        simple_family=simple_family,
        simple_arm=admitted.inputs.lock.simple_arm,
        failed_seeds=tuple(sorted(failed)),
    )
    return DevelopmentReplay(projection.prefix, diagnostic, tuple(learned_seeds))
