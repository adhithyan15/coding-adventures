"""Canonical, bounded checkpoint artifact wire operations."""

from __future__ import annotations

import hashlib
import hmac
import json
import math
import re
import sys
from dataclasses import dataclass
from fractions import Fraction
from typing import TYPE_CHECKING, Any, Literal, TypeGuard, cast

if TYPE_CHECKING:
    from sensor_gap_baseline import FeatureScaler
    from sensor_gap_task import ModelFeatures, SensorRow

    from sensor_gap_comparison import UciCandidateAttempt, UciScoreRecord

MAX_ARTIFACT_BYTES = 32 * 1024
MAX_NESTING_DEPTH = 16
MAX_COLLECTION_ITEMS = 512
MAX_NUMBER_TOKEN_BYTES = 128
_JSON_NUMBER_RUN = re.compile(r"[-+0-9.eE]+")
_ASCII_WRITER_MIN_CHARS = 32
_ASCII_WRITER_CHUNK_BYTES = 1024

# Unescaped ASCII, excluding quote and backslash. A match span gives the
# wire byte count directly without taking a substring.
_JSON_ASCII_STRING_RUN = re.compile(r"[\x20-\x21\x23-\x5b\x5d-\x7f]+")


@dataclass(frozen=True, slots=True)
class ValidatedCheckpoint:
    """One validated standalone checkpoint document and its step identity."""

    step: Literal[0, 128, 256]
    sha256: str
    document_json: bytes


@dataclass(frozen=True, slots=True)
class ValidatedArtifactEnvelope:
    """Trusted canonical envelope bytes and its checked checkpoint records."""

    document_json: bytes
    sha256: str
    checkpoints: tuple[ValidatedCheckpoint, ValidatedCheckpoint, ValidatedCheckpoint]


@dataclass(frozen=True, slots=True)
class ArtifactBaselineLock:
    family: str
    mae_c: float


@dataclass(frozen=True, slots=True)
class ArtifactDatasetProvenance:
    dataset_id: int
    member_name: str
    member_bytes: int
    member_sha256: str
    archive_sha256: str
    citation: str
    article_doi: str
    source_uri: str
    license_uri: str
    timezone: str
    modifications: tuple[str, ...]


@dataclass(frozen=True, slots=True)
class ArtifactExportMetadata:
    source_sha256: str
    wheel_sha256: str
    dataset: ArtifactDatasetProvenance


@dataclass(frozen=True, slots=True)
class ArtifactDevelopmentExample:
    series_id: str
    gap_start_step: int
    anchor: SensorRow
    features: tuple[ModelFeatures, ModelFeatures, ModelFeatures]


@dataclass(frozen=True, slots=True)
class ArtifactExportState:
    attempts: tuple[UciCandidateAttempt, ...]
    validation_scores: tuple[UciScoreRecord, ...]
    arm_scalers: tuple[tuple[str, FeatureScaler], ...]
    baseline_lock: ArtifactBaselineLock
    development_example: ArtifactDevelopmentExample
    metadata: ArtifactExportMetadata


@dataclass(frozen=True, slots=True)
class ArtifactExportResult:
    status: Literal["exported", "benchmark-only"]
    artifact: ValidatedArtifactEnvelope | None
    selected_arm: str | None
    specimen_mae_c: float | None
    family_mean_mae_c: float | None


@dataclass(frozen=True, slots=True)
class ArtifactReplayResult:
    keys: tuple[tuple[str, int, int], tuple[str, int, int], tuple[str, int, int]]
    residuals_c: tuple[float, float, float]
    temperatures_c: tuple[float, float, float]


def _mean_validation_mae(seed_maes: tuple[float, ...]) -> float:
    """Pool three validated finite nonnegative binary64 MAEs."""
    try:
        return math.fsum(seed_maes) / 3
    except OverflowError:
        # The mean is bounded by the largest seed MAE even when the
        # sum overflows. Divide the exact sum before rounding once.
        return float(sum(Fraction(mae) for mae in seed_maes) / 3)


def export_artifact(state: ArtifactExportState) -> ArtifactExportResult:
    """Export one selected validation specimen without running a model."""
    if type(state) is not ArtifactExportState:
        raise TypeError("state must be an ArtifactExportState")
    from sensor_gap_baseline import FeatureScaler
    from sensor_gap_task import ModelFeatures, SensorRow

    from sensor_gap_comparison import (
        CandidateAttempt,
        CheckpointSlot,
        ScoreSummary,
        UciCandidateAttempt,
        UciScoreRecord,
    )
    from sensor_gap_comparison.uci import _selection_key

    arms = ("real", "synthetic", "mixed")
    seeds = (7, 17, 27)
    if type(state.attempts) is not tuple or len(state.attempts) != 9:
        raise ValueError("export requires the exact arm and seed attempt matrix")
    attempts_by_key: dict[tuple[str, int], CandidateAttempt] = {}
    for item in state.attempts:
        if (
            type(item) is not UciCandidateAttempt
            or type(item.arm) is not str
            or item.arm not in arms
        ):
            raise ValueError("export attempts must be fixed UCI arm records")
        attempt = item.attempt
        if (
            type(attempt) is not CandidateAttempt
            or type(attempt.candidate_name) is not str
            or attempt.candidate_name != "tanh4"
            or type(attempt.seed) is not int
            or attempt.seed not in seeds
            or type(attempt.status) is not str
            or attempt.status not in ("success", "failed")
        ):
            raise ValueError("export attempt identity or status is invalid")
        key = (item.arm, attempt.seed)
        if key in attempts_by_key:
            raise ValueError("export attempt arm and seed pairs must be unique")
        attempts_by_key[key] = attempt
    if set(attempts_by_key) != {(arm, seed) for arm in arms for seed in seeds}:
        raise ValueError("export attempt matrix is incomplete")

    if type(state.validation_scores) is not tuple or len(state.validation_scores) > 9:
        raise ValueError("validation scores must be an immutable tuple")
    scores_by_key: dict[tuple[str, int], float] = {}
    for record in state.validation_scores:
        if (
            type(record) is not UciScoreRecord
            or type(record.split) is not str
            or record.split != "validation"
            or type(record.family) is not str
            or record.family != "tanh4"
            or type(record.arm) is not str
            or record.arm not in arms
            or type(record.seed) is not int
            or record.seed not in seeds
            or type(record.summary) is not ScoreSummary
            or type(record.summary.count) is not int
            or record.summary.count != 153
        ):
            raise ValueError("export scores must be fixed tanh4 validation records")
        key = (record.arm, record.seed)
        if key in scores_by_key:
            raise ValueError("export validation score keys must be unique")
        if attempts_by_key[key].status != "success":
            raise ValueError("failed attempts cannot have validation scores")
        scores_by_key[key] = _require_number(
            record.summary.mae, "seed validation MAE", minimum=0.0
        )
        _require_number(record.summary.p95, "seed validation p95", minimum=0.0)
    if {
        key for key, attempt in attempts_by_key.items() if attempt.status == "success"
    } != set(scores_by_key):
        raise ValueError("every successful attempt needs one validation score")

    if type(state.arm_scalers) is not tuple or len(state.arm_scalers) != len(arms):
        raise ValueError("export requires one frozen scaler for each arm")
    scalers: dict[str, FeatureScaler] = {}
    for entry in state.arm_scalers:
        if (
            type(entry) is not tuple
            or len(entry) != 2
            or type(entry[0]) is not str
            or entry[0] not in arms
            or type(entry[1]) is not FeatureScaler
            or entry[0] in scalers
        ):
            raise ValueError("export arm scalers have invalid types or identities")
        scalers[entry[0]] = entry[1]
    if tuple(scalers) != arms:
        raise ValueError("export arm scaler order must be canonical")

    if type(state.baseline_lock) is not ArtifactBaselineLock:
        raise TypeError("baseline lock must be an ArtifactBaselineLock")
    if type(
        state.baseline_lock.family
    ) is not str or state.baseline_lock.family not in (
        "carry-forward",
        "neighbor-change",
        "linear",
    ):
        raise ValueError("strongest simple baseline family is invalid")
    baseline_mae = _require_number(
        state.baseline_lock.mae_c, "strongest simple baseline MAE", minimum=0.0
    )

    eligible = []
    for arm in arms:
        if all(attempts_by_key[(arm, seed)].status == "success" for seed in seeds):
            seed_maes = tuple(scores_by_key[(arm, seed)] for seed in seeds)
            family_mae = _mean_validation_mae(seed_maes)
            eligible.append((arm, family_mae))
    if not eligible:
        return ArtifactExportResult("benchmark-only", None, None, None, None)
    selected_arm, family_mae = min(
        eligible, key=lambda item: _selection_key("tanh4", item[0], item[1])
    )
    specimen_mae = scores_by_key[(selected_arm, 7)]

    selected_attempt = attempts_by_key[(selected_arm, 7)]
    if (
        type(selected_attempt.completed_updates) is not int
        or selected_attempt.completed_updates != 256
        or type(selected_attempt.attempted_updates) is not int
        or selected_attempt.attempted_updates != 256
        or type(selected_attempt.checkpoints) is not tuple
        or len(selected_attempt.checkpoints) != 3
    ):
        raise ValueError("selected seed-7 attempt lacks its fixed checkpoint triplet")
    checkpoint_slots = []
    for slot, expected_step in zip(
        selected_attempt.checkpoints, (0, 128, 256), strict=True
    ):
        if (
            type(slot) is not CheckpointSlot
            or type(slot.step) is not int
            or slot.step != expected_step
            or type(slot.parity) is not str
            or slot.parity != "pass"
            or type(slot.document_json) is not bytes
            or type(slot.canonical_json_bytes) is not int
            or slot.canonical_json_bytes != len(slot.document_json)
        ):
            raise ValueError("selected checkpoint slot identity or parity is invalid")
        checkpoint = read_artifact(slot.document_json, expected_sha256=slot.sha256)
        checkpoint_slots.append(
            {"checkpoint": checkpoint, "sha256": slot.sha256, "step": expected_step}
        )

    if type(state.development_example) is not ArtifactDevelopmentExample:
        raise TypeError("development example must be an ArtifactDevelopmentExample")
    example = state.development_example
    if (
        type(example.anchor) is not SensorRow
        or type(example.features) is not tuple
        or len(example.features) != 3
        or any(type(feature) is not ModelFeatures for feature in example.features)
    ):
        raise ValueError("development example must contain owned immutable inputs")
    development_example = {
        "series_id": example.series_id,
        "gap_start_step": example.gap_start_step,
        "gap_steps": 3,
        "masked_channels": ["T4", "RH_4"],
        "anchor": {
            "series_id": example.anchor.series_id,
            "step": example.anchor.step,
            "temperatures_c": list(example.anchor.temperatures_c),
            "humidities_percent": list(example.anchor.humidities_percent),
        },
        "features": [
            {
                "neighbors": list(feature.neighbors),
                "preceding_t4_c": feature.preceding_t4_c,
                "elapsed_steps": feature.elapsed_steps,
            }
            for feature in example.features
        ],
    }

    if type(state.metadata) is not ArtifactExportMetadata:
        raise TypeError("metadata must be an ArtifactExportMetadata")
    if type(state.metadata.dataset) is not ArtifactDatasetProvenance:
        raise TypeError("dataset must be an ArtifactDatasetProvenance")
    provenance = state.metadata.dataset
    if (
        type(provenance.modifications) is not tuple
        or len(provenance.modifications) != 5
    ):
        raise ValueError("dataset modifications must be a fixed immutable tuple")
    document = {
        "artifact_version": 1,
        "source": {
            "comparison_identity": "uci-374/indoor-v1/real-synthetic-mixed-v1",
            "preprocessing_identity": (
                "sensor-gap-baseline/features-v1/population-v1/residual-v1"
            ),
            "source_sha256": state.metadata.source_sha256,
            "wheel_sha256": state.metadata.wheel_sha256,
        },
        "dataset": {
            "dataset_id": provenance.dataset_id,
            "member_name": provenance.member_name,
            "member_bytes": provenance.member_bytes,
            "member_sha256": provenance.member_sha256,
            "archive_sha256": provenance.archive_sha256,
            "citation": provenance.citation,
            "article_doi": provenance.article_doi,
            "source_uri": provenance.source_uri,
            "license_uri": provenance.license_uri,
            "timezone": provenance.timezone,
            "modifications": list(provenance.modifications),
        },
        "split": {
            "training": "train",
            "selection": "validation",
            "development": "development",
        },
        "generator": {
            "identity": "sensor-gap-task/synthetic-v1/panel-v1",
            "version": 1,
        },
        "masked_channels": ["T4", "RH_4"],
        "feature_order": [
            "preceding_T4",
            "elapsed_steps",
            "median_temperature_change",
            "median_humidity_change",
            "T5_change",
            "T3_change",
            "RH_5_change",
            "temperature_change_mad",
        ],
        "feature_units": [
            "degC",
            "steps",
            "degC",
            "percent",
            "degC",
            "degC",
            "percent",
            "degC",
        ],
        "scaler": {
            "means": list(scalers[selected_arm].means),
            "scales": list(scalers[selected_arm].scales),
        },
        "residual": {
            "formula": "T4 - preceding_T4",
            "anchor": "preceding_T4",
            "unit": "degC",
        },
        "specimen": {
            "family": "tanh4",
            "arm": selected_arm,
            "seed": 7,
            "widths": [8, 4, 1],
            "activations": ["tanh", "linear"],
        },
        "comparison": {
            "specimen_mae_c": specimen_mae,
            "family_mean_mae_c": family_mae,
            "strongest_simple_baseline": {
                "family": state.baseline_lock.family,
                "mae_c": baseline_mae,
            },
        },
        "evaluation": {
            "identity": "owned-synthetic-development-v1",
            "split": "development",
        },
        "development_example": development_example,
        "checkpoints": checkpoint_slots,
    }
    encoded = encode_artifact(document)
    artifact = read_validated_artifact(
        encoded, expected_sha256=hashlib.sha256(encoded).hexdigest()
    )
    if tuple(checkpoint.document_json for checkpoint in artifact.checkpoints) != tuple(
        slot.document_json for slot in selected_attempt.checkpoints
    ):
        raise ValueError("validated envelope changed canonical checkpoint bytes")
    return ArtifactExportResult(
        "exported", artifact, selected_arm, specimen_mae, family_mae
    )


def replay_artifact(data: bytes, *, expected_sha256: str) -> ArtifactReplayResult:
    """Replay one owned example from an independently authenticated envelope."""
    document, _ = _read_artifact_with_validated_envelope(
        data, expected_sha256=expected_sha256
    )
    from neural_framework import DenseNetwork
    from sensor_gap_baseline import FeatureScaler, project_gap, transform
    from sensor_gap_task import MaskedExample, ModelFeatures, SensorRow, SplitAssignment

    example_doc = document["development_example"]
    anchor_doc = example_doc["anchor"]
    anchor = SensorRow(
        anchor_doc["series_id"],
        anchor_doc["step"],
        tuple(anchor_doc["temperatures_c"]),
        tuple(anchor_doc["humidities_percent"]),
    )
    features = tuple(
        ModelFeatures(
            tuple(item["neighbors"]),
            item["preceding_t4_c"],
            item["elapsed_steps"],
        )
        for item in example_doc["features"]
    )
    series_id = example_doc["series_id"]
    gap_start_step = example_doc["gap_start_step"]
    example = MaskedExample(
        features,
        (None, None, None),
        (False, False, False),
        ("T4", "RH_4"),
        "validation",
        3,
    )
    assignment = SplitAssignment(
        series_id,
        "validation",
        0,
        gap_start_step + 3,
        36,
        gap_start_step,
    )
    projected = project_gap(
        example,
        series_id=series_id,
        gap_start_step=gap_start_step,
        assignment=assignment,
        anchor=anchor,
    )
    scaler_doc = document["scaler"]
    scaler = FeatureScaler(tuple(scaler_doc["means"]), tuple(scaler_doc["scales"]))
    scaled = transform(projected, scaler)
    if len(scaled.rows) != 3 or any(row is None for row in scaled.rows):
        raise ValueError("artifact replay requires exactly three projected rows")
    # The authenticated outer document owns this checkpoint, whose digest and
    # shape were checked with the rest of the ordered triplet before replay.
    checkpoint_document = document["checkpoints"][2]["checkpoint"]
    model = DenseNetwork.from_checkpoint(checkpoint_document)
    predictions = model.predict([list(row) for row in scaled.rows if row is not None])
    if type(predictions) is not list or len(predictions) != 3:
        raise ValueError("checkpoint replay returned an invalid output shape")
    residuals = []
    temperatures = []
    anchor_t4 = anchor.temperatures_c[3]
    if anchor_t4 is None:
        raise ValueError("artifact replay anchor T4 must be observed")
    for prediction in predictions:
        if type(prediction) is not list or len(prediction) != 1:
            raise ValueError("checkpoint replay returned an invalid output shape")
        residual = _require_number(prediction[0], "replayed residual")
        temperature = _require_number(anchor_t4 + residual, "reconstructed T4")
        residuals.append(residual)
        temperatures.append(temperature)
    keys: tuple[tuple[str, int, int], tuple[str, int, int], tuple[str, int, int]] = (
        (series_id, gap_start_step, 0),
        (series_id, gap_start_step, 1),
        (series_id, gap_start_step, 2),
    )
    return ArtifactReplayResult(
        keys,
        cast(tuple[float, float, float], tuple(residuals)),
        cast(tuple[float, float, float], tuple(temperatures)),
    )


def read_validated_artifact(
    data: bytes, *, expected_sha256: str
) -> ValidatedArtifactEnvelope:
    """Read one fully validated artifact after checking its outer identity."""
    _, validated = _read_artifact_with_validated_envelope(
        data, expected_sha256=expected_sha256
    )
    return validated


def _read_artifact_with_validated_envelope(
    data: bytes, *, expected_sha256: str
) -> tuple[dict[str, Any], ValidatedArtifactEnvelope]:
    """Share one authenticated outer parse with the validated envelope."""
    document = read_artifact(data, expected_sha256=expected_sha256)
    _validate_envelope_document(document)
    slots = document["checkpoints"]
    expected_checkpoint_digests = tuple(slot["sha256"] for slot in slots)
    checkpoints = validate_checkpoint_triplet(
        slots,
        expected_sha256s=expected_checkpoint_digests,  # type: ignore[arg-type]
    )
    validated = ValidatedArtifactEnvelope(
        data, hashlib.sha256(data).hexdigest(), checkpoints
    )
    return document, validated


def validate_checkpoint_triplet(
    checkpoints: object,
    *,
    expected_sha256s: tuple[str, str, str],
) -> tuple[ValidatedCheckpoint, ValidatedCheckpoint, ValidatedCheckpoint]:
    """Validate three accepted-wire slots without restoring or running a model."""
    expected_steps: tuple[Literal[0], Literal[128], Literal[256]] = (0, 128, 256)
    if type(checkpoints) is not list or len(checkpoints) != len(expected_steps):
        raise ValueError("checkpoint triplet must contain exactly three slots")
    if type(expected_sha256s) is not tuple or len(expected_sha256s) != len(
        expected_steps
    ):
        raise ValueError("expected checkpoint digests must be an ordered three-tuple")

    records = []
    for slot, expected_step, expected_digest in zip(
        checkpoints, expected_steps, expected_sha256s, strict=True
    ):
        slot = _require_exact_fields(slot, {"checkpoint", "sha256", "step"}, "slot")
        slot_step = slot["step"]
        if type(slot_step) is not int or slot_step != expected_step:
            raise ValueError("checkpoint slots must be ordered at steps 0, 128, 256")

        slot_digest = _checked_digest(slot["sha256"], "slot checkpoint digest")
        trusted_digest = _checked_digest(
            expected_digest, "independent expected checkpoint digest"
        )
        document = _require_exact_fields(
            slot["checkpoint"], {"format", "version", "step", "layers"}, "checkpoint"
        )
        if (
            type(document["format"]) is not str
            or document["format"] != "coding-adventures-dense"
            or type(document["version"]) is not int
            or document["version"] != 1
            or type(document["step"]) is not int
            or document["step"] != expected_step
        ):
            raise ValueError("checkpoint format, version, or step is invalid")

        layers = document["layers"]
        if type(layers) is not list or len(layers) != 2:
            raise ValueError("tanh4 checkpoint must contain exactly two layers")
        for layer, activation, input_width, output_width in zip(
            layers, ("tanh", "linear"), (8, 4), (4, 1), strict=True
        ):
            layer = _require_exact_fields(
                layer, {"activation", "biases", "weights"}, "layer"
            )
            weights = layer["weights"]
            biases = layer["biases"]
            if (
                type(layer["activation"]) is not str
                or layer["activation"] != activation
                or type(weights) is not list
                or len(weights) != input_width
                or type(biases) is not list
                or len(biases) != output_width
            ):
                message = "tanh4 checkpoint layer shape or activation is invalid"
                raise ValueError(message)
            for row in weights:
                if type(row) is not list or len(row) != output_width:
                    raise ValueError("tanh4 checkpoint weight shape is invalid")
                for value in row:
                    _require_finite_checkpoint_number(value)
            for value in biases:
                _require_finite_checkpoint_number(value)

        document_json = encode_artifact(document)
        observed_digest = hashlib.sha256(document_json).hexdigest()
        if not hmac.compare_digest(
            observed_digest, slot_digest
        ) or not hmac.compare_digest(observed_digest, trusted_digest):
            raise ValueError(
                "checkpoint digest does not match its independent expectation"
            )
        records.append(
            ValidatedCheckpoint(
                cast(Literal[0, 128, 256], expected_step),
                observed_digest,
                document_json,
            )
        )
    return (records[0], records[1], records[2])


def _require_exact_fields(
    value: object, fields: set[str], name: str
) -> dict[str, object]:
    if type(value) is not dict or len(value) != len(fields):
        raise ValueError(f"{name} fields must be exact")
    if any(type(key) is not str for key in value):
        raise ValueError(f"{name} fields must be exact")
    if set(value) != fields:
        raise ValueError(f"{name} fields must be exact")
    checked: dict[str, object] = value
    return checked


def _checked_digest(value: object, name: str) -> str:
    if (
        type(value) is not str
        or len(value) != 64
        or any(character not in "0123456789abcdef" for character in value)
    ):
        raise ValueError(f"{name} must be lowercase SHA-256 hex")
    return value


def _require_finite_checkpoint_number(value: object) -> None:
    if type(value) not in (int, float):
        raise ValueError("checkpoint weights and biases must be numeric")
    try:
        finite = math.isfinite(float(cast(int | float, value)))
    except OverflowError as error:
        raise ValueError("checkpoint weights and biases must be finite") from error
    if not finite:
        raise ValueError("checkpoint weights and biases must be finite")


def _require_array(value: object, count: int, name: str) -> list[Any]:
    if type(value) is not list or len(value) != count:
        raise ValueError(f"{name} must contain exactly {count} entries")
    return value


def _require_number(
    value: object,
    name: str,
    *,
    minimum: float | None = None,
    maximum: float | None = None,
    normal_positive: bool = False,
) -> float:
    if type(value) not in (int, float):
        raise ValueError(f"{name} must be a finite non-boolean number")
    try:
        converted = float(cast(int | float, value))
    except OverflowError as error:
        raise ValueError(f"{name} must be finite") from error
    if not math.isfinite(converted):
        raise ValueError(f"{name} must be finite")
    if minimum is not None and converted < minimum:
        raise ValueError(f"{name} is below its allowed range")
    if maximum is not None and converted > maximum:
        raise ValueError(f"{name} is above its allowed range")
    if normal_positive and converted < sys.float_info.min:
        raise ValueError(f"{name} must be a positive normal number")
    return converted


def _require_optional_number(
    value: object,
    name: str,
    minimum: float,
    maximum: float,
) -> None:
    if value is not None:
        _require_number(value, name, minimum=minimum, maximum=maximum)


def _valid_series_id(value: object) -> TypeGuard[str]:
    if type(value) is not str or not 1 <= len(value) <= 64:
        return False
    first = value[0]
    if not ("A" <= first <= "Z" or "a" <= first <= "z" or "0" <= first <= "9"):
        return False
    return all(
        "A" <= char <= "Z" or "a" <= char <= "z" or "0" <= char <= "9" or char in "._-"
        for char in value
    )


def _validate_envelope_document(document: object) -> None:
    """Validate the exact v1 envelope after generic bounded wire readback."""
    root_fields = {
        "artifact_version",
        "source",
        "dataset",
        "split",
        "generator",
        "masked_channels",
        "feature_order",
        "feature_units",
        "scaler",
        "residual",
        "specimen",
        "comparison",
        "evaluation",
        "development_example",
        "checkpoints",
    }
    document = _require_exact_fields(document, root_fields, "artifact")
    if (
        type(document["artifact_version"]) is not int
        or document["artifact_version"] != 1
    ):
        raise ValueError("artifact version is unsupported")

    source = _require_exact_fields(
        document["source"],
        {
            "comparison_identity",
            "preprocessing_identity",
            "source_sha256",
            "wheel_sha256",
        },
        "source",
    )
    if (
        source["comparison_identity"] != "uci-374/indoor-v1/real-synthetic-mixed-v1"
        or source["preprocessing_identity"]
        != "sensor-gap-baseline/features-v1/population-v1/residual-v1"
    ):
        raise ValueError("source identities differ from the fixed comparison")
    _checked_digest(source["source_sha256"], "source digest")
    _checked_digest(source["wheel_sha256"], "wheel digest")

    dataset = _require_exact_fields(
        document["dataset"],
        {
            "dataset_id",
            "member_name",
            "member_bytes",
            "member_sha256",
            "archive_sha256",
            "citation",
            "article_doi",
            "source_uri",
            "license_uri",
            "timezone",
            "modifications",
        },
        "dataset",
    )
    dataset_strings = {
        "member_name": "energydata_complete.csv",
        "citation": "Candanedo (2017), UCI DOI 10.24432/C5VC8G",
        "article_doi": "10.1016/j.enbuild.2017.01.083",
        "source_uri": "https://archive.ics.uci.edu/dataset/374/appliances+energy+prediction",
        "license_uri": "https://creativecommons.org/licenses/by/4.0/",
        "timezone": "UNKNOWN",
    }
    if type(dataset["dataset_id"]) is not int or dataset["dataset_id"] != 374:
        raise ValueError("dataset ID is not UCI 374")
    if (
        type(dataset["member_bytes"]) is not int
        or dataset["member_bytes"] != 11_979_363
    ):
        raise ValueError("dataset member size is not pinned")
    for key, expected in dataset_strings.items():
        if type(dataset[key]) is not str or dataset[key] != expected:
            raise ValueError(f"dataset {key} is not pinned")
    if (
        dataset["member_sha256"]
        != "2820bf712ad0275cb18b85a05250926100d8e65ebb9f4d2d016ca91ea152a25d"
        or dataset["archive_sha256"]
        != "2fccf354445d886e7917620b0195db1f3e3e34d5a067a93b844694a4c561255a"
    ):
        raise ValueError("dataset archive or member digest is not pinned")
    modifications = _require_array(dataset["modifications"], 5, "modifications")
    if modifications != [
        "Canonical CSV member bytes verified before parsing.",
        "Loaded source rows [0, 8640) in original order without rounding.",
        "Excluded outdoor T6 and RH_6 from indoor sensor rows.",
        "Excluded weather, appliance and lights columns from task features.",
        "Source timestamps are naive text; timezone is unknown.",
    ]:
        raise ValueError("dataset modifications differ from the fixed profile")

    split = _require_exact_fields(
        document["split"], {"training", "selection", "development"}, "split"
    )
    if split != {
        "training": "train",
        "selection": "validation",
        "development": "development",
    }:
        raise ValueError("split roles differ from the fixed comparison")
    generator = _require_exact_fields(
        document["generator"], {"identity", "version"}, "generator"
    )
    if (
        type(generator["identity"]) is not str
        or generator["identity"] != "sensor-gap-task/synthetic-v1/panel-v1"
        or type(generator["version"]) is not int
        or generator["version"] != 1
    ):
        raise ValueError("generator identity or version is invalid")

    masked_channels = _require_array(document["masked_channels"], 2, "masked_channels")
    if masked_channels != ["T4", "RH_4"]:
        raise ValueError("mask order differs from the fixed task")
    feature_order = _require_array(document["feature_order"], 8, "feature_order")
    feature_units = _require_array(document["feature_units"], 8, "feature_units")
    if feature_order != [
        "preceding_T4",
        "elapsed_steps",
        "median_temperature_change",
        "median_humidity_change",
        "T5_change",
        "T3_change",
        "RH_5_change",
        "temperature_change_mad",
    ]:
        raise ValueError("feature order differs from the projection")
    if feature_units != [
        "degC",
        "steps",
        "degC",
        "percent",
        "degC",
        "degC",
        "percent",
        "degC",
    ]:
        raise ValueError("feature units differ from the projection")

    scaler = _require_exact_fields(document["scaler"], {"means", "scales"}, "scaler")
    means = _require_array(scaler["means"], 8, "scaler means")
    scales = _require_array(scaler["scales"], 8, "scaler scales")
    for index, value in enumerate(means):
        _require_number(value, f"scaler mean {index}")
    for index, value in enumerate(scales):
        _require_number(value, f"scaler scale {index}", normal_positive=True)

    residual = _require_exact_fields(
        document["residual"], {"formula", "anchor", "unit"}, "residual"
    )
    if residual != {
        "formula": "T4 - preceding_T4",
        "anchor": "preceding_T4",
        "unit": "degC",
    }:
        raise ValueError("residual definition differs from the fixed target")
    specimen = _require_exact_fields(
        document["specimen"],
        {"family", "arm", "seed", "widths", "activations"},
        "specimen",
    )
    widths = _require_array(specimen["widths"], 3, "specimen widths")
    activations = _require_array(specimen["activations"], 2, "specimen activations")
    if (
        type(specimen["family"]) is not str
        or specimen["family"] != "tanh4"
        or type(specimen["arm"]) is not str
        or specimen["arm"] not in ("real", "synthetic", "mixed")
        or type(specimen["seed"]) is not int
        or specimen["seed"] != 7
        or any(type(width) is not int for width in widths)
        or widths != [8, 4, 1]
        or any(type(activation) is not str for activation in activations)
        or activations != ["tanh", "linear"]
    ):
        raise ValueError("specimen identity or topology is invalid")

    comparison = _require_exact_fields(
        document["comparison"],
        {"specimen_mae_c", "family_mean_mae_c", "strongest_simple_baseline"},
        "comparison",
    )
    specimen_mae = _require_number(
        comparison["specimen_mae_c"], "specimen MAE", minimum=0.0
    )
    family_mean_mae = _require_number(
        comparison["family_mean_mae_c"], "family mean MAE", minimum=0.0
    )
    baseline = _require_exact_fields(
        comparison["strongest_simple_baseline"], {"family", "mae_c"}, "simple baseline"
    )
    if type(baseline["family"]) is not str or baseline["family"] not in (
        "carry-forward",
        "neighbor-change",
        "linear",
    ):
        raise ValueError("strongest simple baseline family is invalid")
    _require_number(baseline["mae_c"], "simple baseline MAE", minimum=0.0)

    # The other two seed MAEs are nonnegative. Divide the specimen MAE
    # to apply the rounded bound without risking an overflowing product.
    if family_mean_mae < specimen_mae / 3.0:
        raise ValueError("family mean MAE is below the specimen contribution")

    evaluation = _require_exact_fields(
        document["evaluation"], {"identity", "split"}, "evaluation"
    )
    if evaluation != {
        "identity": "owned-synthetic-development-v1",
        "split": "development",
    }:
        raise ValueError("evaluation identity is not the owned development fixture")
    _validate_development_example(document["development_example"], masked_channels)

    slots = _require_array(document["checkpoints"], 3, "checkpoints")
    for slot in slots:
        _require_exact_fields(slot, {"checkpoint", "sha256", "step"}, "slot")


def _validate_development_example(example: object, mask: list[Any]) -> None:
    example = _require_exact_fields(
        example,
        {
            "series_id",
            "gap_start_step",
            "gap_steps",
            "masked_channels",
            "anchor",
            "features",
        },
        "development example",
    )
    series_id = example["series_id"]
    if not _valid_series_id(series_id) or not series_id.startswith("owned-synthetic-"):
        raise ValueError("development example series ID is invalid")
    gap_start = example["gap_start_step"]
    if type(gap_start) is not int or not 36 <= gap_start <= 9997:
        raise ValueError("development gap start is outside the task bounds")
    if type(example["gap_steps"]) is not int or example["gap_steps"] != 3:
        raise ValueError("development gap must contain three steps")
    if _require_array(example["masked_channels"], 2, "example mask") != mask:
        raise ValueError("development example mask differs from the artifact mask")

    anchor = _require_exact_fields(
        example["anchor"],
        {"series_id", "step", "temperatures_c", "humidities_percent"},
        "anchor",
    )
    if anchor["series_id"] != series_id:
        raise ValueError("anchor and development example series IDs differ")
    anchor_step = anchor["step"]
    if type(anchor_step) is not int or not gap_start - 36 <= anchor_step < gap_start:
        raise ValueError("anchor step is outside the preceding 36 steps")
    temperatures = _require_array(anchor["temperatures_c"], 9, "anchor temperatures")
    humidities = _require_array(anchor["humidities_percent"], 9, "anchor humidities")
    for index, value in enumerate(temperatures):
        _require_optional_number(value, f"anchor temperature {index}", -50.0, 60.0)
    for index, value in enumerate(humidities):
        _require_optional_number(value, f"anchor humidity {index}", 0.0, 100.0)
    anchor_t4 = temperatures[3]
    if anchor_t4 is None:
        raise ValueError("anchor T4 must be observed")

    features = _require_array(example["features"], 3, "development features")
    for index, feature in enumerate(features):
        feature = _require_exact_fields(
            feature,
            {"neighbors", "preceding_t4_c", "elapsed_steps"},
            "feature input",
        )
        neighbors = _require_array(feature["neighbors"], 14, "feature neighbors")
        for neighbor_index, value in enumerate(neighbors):
            if neighbor_index < 7:
                _require_optional_number(value, "temperature neighbor", -50.0, 60.0)
            else:
                _require_optional_number(value, "humidity neighbor", 0.0, 100.0)
        preceding = _require_number(
            feature["preceding_t4_c"], "preceding T4", minimum=-50.0, maximum=60.0
        )
        if preceding != float(anchor_t4):
            raise ValueError("preceding T4 differs from the owned anchor")
        elapsed = feature["elapsed_steps"]
        if type(elapsed) is not int or elapsed != gap_start - anchor_step + index:
            raise ValueError("feature elapsed distance differs from its anchor")


def _bounded_utf8_size(value: str) -> int:
    """Count UTF-8 bytes without allocating an unbounded encoded copy."""
    # ASCII code points occupy one UTF-8 byte each, even when JSON escapes
    # them later. The writer independently caps the complete escaped output.
    if value.isascii():
        size = len(value)
        if size > MAX_ARTIFACT_BYTES:
            raise ValueError("artifact string exceeds the byte limit")
        return size

    size = 0
    for character in value:
        codepoint = ord(character)
        if 0xD800 <= codepoint <= 0xDFFF:
            raise ValueError("artifact strings must be valid Unicode")
        size += (
            1
            if codepoint <= 0x7F
            else 2
            if codepoint <= 0x7FF
            else 3
            if codepoint <= 0xFFFF
            else 4
        )
        if size > MAX_ARTIFACT_BYTES:
            raise ValueError("artifact string exceeds the byte limit")
    return size


def _check_parsed_values(value: object) -> None:
    """Check parser results that JSON lexical scanning cannot classify by type."""
    if type(value) is float:
        if not math.isfinite(value):
            raise ValueError("artifact numbers must be finite")
        return
    if type(value) is str:
        _bounded_utf8_size(value)
        return
    if type(value) is list:
        for item in value:
            _check_parsed_values(item)
        return
    if type(value) is dict:
        for key, item in value.items():
            _bounded_utf8_size(key)
            _check_parsed_values(item)


def _integer_token(value: int) -> str:
    """Bound integer conversion before materializing a decimal token."""
    if value.bit_length() > 426:
        raise ValueError("artifact integer token exceeds the number limit")
    token = str(value)
    if len(token) > MAX_NUMBER_TOKEN_BYTES:
        raise ValueError("artifact integer token exceeds the number limit")
    return token


class _JsonScanner:
    """Check JSON structure and lexical bounds before json.loads allocates it."""

    def __init__(self, text: str) -> None:
        self.text = text
        self.position = 0

    def _skip_space(self) -> None:
        while self.position < len(self.text) and self.text[self.position] in " \t\r\n":
            self.position += 1

    def _take(self, expected: str) -> None:
        if self.position >= len(self.text) or self.text[self.position] != expected:
            raise ValueError("artifact JSON structure is invalid")
        self.position += 1

    def _string(self) -> None:
        self._take('"')
        raw_size = 0
        while self.position < len(self.text):
            character = self.text[self.position]
            if character == '"':
                self.position += 1
                return
            width = 1
            if " " <= character <= "\x7f" and character != "\\":
                run = _JSON_ASCII_STRING_RUN.match(self.text, self.position)
                assert run is not None  # The quote case has already returned.
                width = run.end() - self.position
                raw_size += width
            else:
                raw_size += len(character.encode("utf-8"))
            if raw_size > MAX_ARTIFACT_BYTES:
                raise ValueError("artifact string exceeds the byte limit")
            if ord(character) < 0x20:
                raise ValueError("artifact JSON string contains a control character")
            if character == "\\":
                self.position += 1
                if self.position >= len(self.text):
                    raise ValueError("artifact JSON string escape is truncated")
                escape = self.text[self.position]
                raw_size += len(escape.encode("utf-8"))
                if escape == "u":
                    digits = self.text[self.position + 1 : self.position + 5]
                    if len(digits) != 4 or any(
                        digit not in "0123456789abcdefABCDEF" for digit in digits
                    ):
                        raise ValueError("artifact JSON Unicode escape is invalid")
                    raw_size += len(digits)
                    if raw_size > MAX_ARTIFACT_BYTES:
                        raise ValueError("artifact string exceeds the byte limit")
                    self.position += 5
                    continue
                if escape not in '"\\/bfnrt':
                    raise ValueError("artifact JSON escape is invalid")
            self.position += width
        raise ValueError("artifact JSON string is unterminated")

    def _number(self) -> None:
        # One extra character distinguishes the limit from an overlong token.
        start = self.position
        match = _JSON_NUMBER_RUN.match(
            self.text, start, start + MAX_NUMBER_TOKEN_BYTES + 1
        )
        if match is None:
            return
        self.position = match.end()
        if self.position - start > MAX_NUMBER_TOKEN_BYTES:
            raise ValueError("artifact number token exceeds the number limit")

    def _array(self, depth: int) -> None:
        self._take("[")
        self._skip_space()
        if self.position < len(self.text) and self.text[self.position] == "]":
            self.position += 1
            return
        count = 0
        while True:
            count += 1
            if count > MAX_COLLECTION_ITEMS:
                raise ValueError("artifact array exceeds the item limit")
            self._value(depth + 1)
            self._skip_space()
            if self.position < len(self.text) and self.text[self.position] == "]":
                self.position += 1
                return
            self._take(",")
            self._skip_space()

    def _object(self, depth: int) -> None:
        self._take("{")
        self._skip_space()
        if self.position < len(self.text) and self.text[self.position] == "}":
            self.position += 1
            return
        count = 0
        while True:
            count += 1
            if count > MAX_COLLECTION_ITEMS:
                raise ValueError("artifact object exceeds the item limit")
            self._string()
            self._skip_space()
            self._take(":")
            self._value(depth + 1)
            self._skip_space()
            if self.position < len(self.text) and self.text[self.position] == "}":
                self.position += 1
                return
            self._take(",")
            self._skip_space()

    def _value(self, depth: int) -> None:
        if depth > MAX_NESTING_DEPTH:
            raise ValueError("artifact nesting exceeds the depth limit")
        self._skip_space()
        if self.position >= len(self.text):
            raise ValueError("artifact JSON value is missing")
        current = self.text[self.position]
        if current == '"':
            self._string()
        elif current == "[":
            self._array(depth)
        elif current == "{":
            self._object(depth)
        elif current == "-" or current.isdigit():
            self._number()
        elif current in "tfn":
            literal = {"t": "true", "f": "false", "n": "null"}[current]
            if not self.text.startswith(literal, self.position):
                raise ValueError("artifact JSON literal is invalid")
            self.position += len(literal)
        elif current in "NI":
            raise ValueError("artifact contains a nonfinite JSON number")
        else:
            raise ValueError("artifact JSON value is invalid")

    def scan(self) -> None:
        """Accept one bounded JSON value and no trailing non-whitespace bytes."""
        self._value(0)
        self._skip_space()
        if self.position != len(self.text):
            raise ValueError("artifact JSON has trailing content")


class _CappedWriter:
    """Emit canonical JSON while refusing the first byte beyond the cap."""

    def __init__(self) -> None:
        self.output = bytearray()

    def _append(self, token: str) -> None:
        encoded = token.encode("utf-8")
        if len(self.output) + len(encoded) > MAX_ARTIFACT_BYTES:
            raise ValueError("artifact exceeds the 32 KiB byte limit")
        self.output.extend(encoded)

    def _string(self, value: str) -> None:
        _bounded_utf8_size(value)
        self._append('"')
        if (
            len(value) >= _ASCII_WRITER_MIN_CHARS
            and _JSON_ASCII_STRING_RUN.fullmatch(value) is not None
        ):
            # Safe ASCII needs no escapes. Bound each temporary encoded chunk
            # and use the same aggregate cap for every part of the wire token.
            for start in range(0, len(value), _ASCII_WRITER_CHUNK_BYTES):
                self._append(value[start : start + _ASCII_WRITER_CHUNK_BYTES])
            self._append('"')
            return
        escapes = {
            '"': '\\"',
            "\\": "\\\\",
            "\b": "\\b",
            "\f": "\\f",
            "\n": "\\n",
            "\r": "\\r",
            "\t": "\\t",
        }
        for character in value:
            escaped = escapes.get(character)
            if escaped is not None:
                self._append(escaped)
            elif ord(character) < 0x20:
                self._append(f"\\u{ord(character):04x}")
            else:
                self._append(character)
        self._append('"')

    def _value(self, value: object, depth: int) -> None:
        if depth > MAX_NESTING_DEPTH:
            raise ValueError("artifact nesting exceeds the depth limit")
        if value is None:
            self._append("null")
        elif type(value) is bool:
            self._append("true" if value else "false")
        elif type(value) is int:
            self._append(_integer_token(value))
        elif type(value) is float:
            if not math.isfinite(value):
                raise ValueError("artifact numbers must be finite")
            # Match the JSON encoder's representation for a finite built-in float.
            self._append(float.__repr__(value))
        elif type(value) is str:
            self._string(value)
        elif type(value) is list:
            if len(value) > MAX_COLLECTION_ITEMS:
                raise ValueError("artifact array exceeds the item limit")
            self._append("[")
            for index, item in enumerate(value):
                if index:
                    self._append(",")
                self._value(item, depth + 1)
            self._append("]")
        elif type(value) is dict:
            if len(value) > MAX_COLLECTION_ITEMS:
                raise ValueError("artifact object exceeds the item limit")
            if any(type(key) is not str for key in value):
                raise ValueError("artifact object keys must be strings")
            self._append("{")
            for index, key in enumerate(sorted(value)):
                if index:
                    self._append(",")
                self._string(key)
                self._append(":")
                self._value(value[key], depth + 1)
            self._append("}")
        else:
            raise ValueError("artifact contains a non-JSON value")

    def encode(self, document: dict[str, Any]) -> bytes:
        self._value(document, 0)
        return bytes(self.output)


def _pairs_without_duplicates(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("artifact contains a duplicate JSON field")
        result[key] = value
    return result


def _canonical_bytes(document: dict[str, Any]) -> bytes:
    return _CappedWriter().encode(document)


def encode_artifact(document: dict[str, Any]) -> bytes:
    """Encode a bounded JSON object as sorted, compact UTF-8 bytes.

    The function is the wire-format slice only: semantic checkpoint fields
    are validated by the completed artifact contract in a later layer.
    """
    if type(document) is not dict:
        raise ValueError("artifact root must be an object")
    return _canonical_bytes(document)


def read_artifact(data: bytes, *, expected_sha256: str) -> dict[str, Any]:
    """Read exact canonical bytes after bounds and independent digest checks."""
    if type(data) is not bytes:
        raise TypeError("artifact input must be immutable bytes")
    if len(data) > MAX_ARTIFACT_BYTES:
        raise ValueError("artifact exceeds the 32 KiB byte limit")
    if type(expected_sha256) is not str or len(expected_sha256) != 64:
        raise ValueError("expected artifact digest must be a SHA-256 hex string")
    try:
        bytes.fromhex(expected_sha256)
    except ValueError as error:
        message = "expected artifact digest must be a SHA-256 hex string"
        raise ValueError(message) from error
    observed = hashlib.sha256(data).hexdigest()
    if not hmac.compare_digest(observed, expected_sha256.lower()):
        raise ValueError("artifact digest does not match the independent expectation")
    try:
        text = data.decode("utf-8")
        _JsonScanner(text).scan()
        document = json.loads(
            text,
            object_pairs_hook=_pairs_without_duplicates,
        )
    except (UnicodeError, json.JSONDecodeError, RecursionError) as error:
        raise ValueError("artifact is not valid bounded JSON") from error
    if type(document) is not dict:
        raise ValueError("artifact root must be an object")
    _check_parsed_values(document)
    if _canonical_bytes(document) != data:
        raise ValueError("artifact bytes are not canonical")
    return document
