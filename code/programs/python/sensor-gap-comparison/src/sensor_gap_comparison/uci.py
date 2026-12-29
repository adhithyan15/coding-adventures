"""Fixed UCI 374 real/synthetic/mixed comparison.

The schedule and every model choice live here as literals. Callers provide the
source bytes and the three narrow collaborators; this module keeps labels on a
separate path and only creates test gaps after validation has fixed the roster.
"""

from __future__ import annotations

import hashlib
import json
import math
import re
import struct
from collections.abc import Mapping
from dataclasses import dataclass, replace
from typing import TYPE_CHECKING, Literal

from neural_framework import DenseNetwork
from sensor_gap_baseline import (
    FeatureScaler,
    ProjectedGap,
    ScaledGap,
    compare_baselines,
)
from sensor_gap_task import (
    Fixture,
    GeneratorConfig,
    IndoorProfile,
    MaskedExample,
    SensorRow,
    SplitAssignment,
    generate_fixture,
    load_uci374_indoor_v1,
    mask_gap,
    split_synthetic_fixtures,
    task_manifest,
)

if TYPE_CHECKING:
    from sensor_gap_comparison import (
        ArtifactDevelopmentExample,
        ArtifactExportMetadata,
        ArtifactExportState,
        CandidateAttempt,
        ScoreSummary,
        UciComparisonReport,
        UciPairedContrast,
        UciScoreRecord,
    )

_SOURCE_IDENTITY = "uci-374/indoor-v1/real-synthetic-mixed-v1"
_PREPROCESSING_IDENTITY = "sensor-gap-baseline/features-v1/population-v1/residual-v1"
_SEEDS = (7, 17, 27)
_GAP_SHAPE = ((36, 3), (84, 12), (144, 36))
_ARMS = ("real", "synthetic", "mixed")
_CANDIDATES = (
    ("linear", (8, 1), ("linear",), 9),
    ("tanh4", (8, 4, 1), ("tanh", "linear"), 41),
)
_MAX_TRAIN_MACS = 13_565_952
_MAX_CHECKPOINT_BYTES = 70_848
_MAX_CHECKPOINT_SLOTS = 54
_ROLE_BOUNDS = {
    "train": (0, 5184),
    "validation": (5184, 6912),
    "test": (6912, 8640),
}
_Key = tuple[str, int, int]


@dataclass(frozen=True, slots=True)
class DevelopmentGapWork:
    """One already projected, role-keyed owned development gap."""

    role: str
    series_id: str
    block: int
    start: int
    length: int
    assignment: SplitAssignment
    example: MaskedExample
    labels: tuple[float, ...]
    anchor: SensorRow
    projected: ProjectedGap
    baseline_carry: tuple[float, ...]
    baseline_neighbor: tuple[float, ...]
    fallback_count: int
    source_id: str


# Keep all established internal annotations and constructors source-compatible.
_GapWork = DevelopmentGapWork


@dataclass(frozen=True, slots=True)
class _TrainingValidationPhase:
    """Exact shared results needed by legacy held-out and artifact paths."""

    scalers: dict
    arm_reports: tuple
    attempts: tuple
    restored: dict
    family_records: dict
    validation_scores: tuple
    pooled: tuple
    locked_simple_family: str
    locked_simple_arm: str | None
    locked_tanh4_arm: str | None


def _uci_schedule_v1() -> tuple[tuple[str, int, int, int, int, int, int], ...]:
    """Return literal role, range, block, start, length and anchor records."""
    return (
        ("train", 0, 5184, 0, 36, 3, 35),
        ("train", 0, 5184, 0, 84, 12, 83),
        ("train", 0, 5184, 0, 144, 36, 143),
        ("train", 0, 5184, 1, 1812, 3, 1811),
        ("train", 0, 5184, 1, 1860, 12, 1859),
        ("train", 0, 5184, 1, 1920, 36, 1919),
        ("train", 0, 5184, 2, 3588, 3, 3587),
        ("train", 0, 5184, 2, 3636, 12, 3635),
        ("train", 0, 5184, 2, 3696, 36, 3695),
        ("validation", 5184, 6912, 0, 5220, 3, 5219),
        ("validation", 5184, 6912, 0, 5268, 12, 5267),
        ("validation", 5184, 6912, 0, 5328, 36, 5327),
        ("validation", 5184, 6912, 1, 5844, 3, 5843),
        ("validation", 5184, 6912, 1, 5892, 12, 5891),
        ("validation", 5184, 6912, 1, 5952, 36, 5951),
        ("validation", 5184, 6912, 2, 6468, 3, 6467),
        ("validation", 5184, 6912, 2, 6516, 12, 6515),
        ("validation", 5184, 6912, 2, 6576, 36, 6575),
        ("test", 6912, 8640, 0, 6948, 3, 6947),
        ("test", 6912, 8640, 0, 6996, 12, 6995),
        ("test", 6912, 8640, 0, 7056, 36, 7055),
        ("test", 6912, 8640, 1, 7572, 3, 7571),
        ("test", 6912, 8640, 1, 7620, 12, 7619),
        ("test", 6912, 8640, 1, 7680, 36, 7679),
        ("test", 6912, 8640, 2, 8196, 3, 8195),
        ("test", 6912, 8640, 2, 8244, 12, 8243),
        ("test", 6912, 8640, 2, 8304, 36, 8303),
    )


def _finite(value: object, field: str) -> float:
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        raise TypeError(f"{field} must be a finite number")
    result = float(value)
    if not math.isfinite(result):
        raise ValueError(f"{field} must be finite")
    return result


def _profile_assignments(profile: object) -> dict[str, SplitAssignment]:
    expected = tuple((role, *bounds) for role, bounds in _ROLE_BOUNDS.items())
    if (
        not isinstance(profile, IndoorProfile)
        or profile.dataset_id != 374
        or profile.member_name != "energydata_complete.csv"
        or profile.source_row_start != 0
        or profile.source_row_stop != 8640
        or profile.timezone != "UNKNOWN"
        or len(profile.rows) != 8640
        or tuple((a.group, a.first_step, a.stop_step) for a in profile.assignments)
        != expected
        or any(row.series_id != "uci374-indoor-v1" for row in profile.rows)
        or any(row.step != index for index, row in enumerate(profile.rows))
    ):
        raise ValueError("canonical loader returned a noncanonical indoor profile")
    return {assignment.group: assignment for assignment in profile.assignments}


def _synthetic_fixtures() -> tuple[tuple[Fixture, ...], tuple[SplitAssignment, ...]]:
    """Build the established five-series synthetic fixture, then retain p00-p02."""
    configs = tuple(
        GeneratorConfig(
            series_id=f"p{index:02d}",
            seed=101 + index,
            rows_per_series=192,
            temperature_offsets_millicelsius=(100 * index,) * 9,
            humidity_offsets_millipercent=(-200 * index,) * 9,
            pulses=(),
            noise_millicelsius=0 if index == 0 else 30,
            dropout_events=(),
            t4_outage_threshold_millicelsius=None,
        )
        for index in range(5)
    )
    # The public five-series panel carries the fixed T4/RH4 dropout. Keep those
    # generator records here too, so synthetic rows have the same source identity.
    from sensor_gap_task import DropoutEvent

    configs = tuple(
        replace(
            config,
            dropout_events=(
                DropoutEvent("T4", 82, 2),
                DropoutEvent("RH_4", 82, 2),
            ),
        )
        for config in configs
    )
    fixtures = tuple(generate_fixture(config) for config in configs)
    assignments = split_synthetic_fixtures(fixtures, task_manifest())
    train_ids = tuple(item.series_id for item in assignments if item.group == "train")
    if train_ids != ("p00", "p01", "p02"):
        raise ValueError("synthetic source split differs from fixed panel")
    return (
        tuple(fixture for fixture in fixtures if fixture.series_id in train_ids),
        tuple(item for item in assignments if item.series_id in train_ids),
    )


def _make_gap(
    *,
    role: str,
    block: int,
    start: int,
    length: int,
    rows: tuple[SensorRow, ...],
    assignment: SplitAssignment,
    projector: object,
    source_id: str,
    fixture: Fixture | None = None,
) -> _GapWork:
    if role != assignment.group:
        raise ValueError("role and chronological assignment disagree")
    masked = mask_gap(rows, start, length, task_manifest(), assignment, fixture=fixture)
    labels = tuple(masked.targets)
    if len(labels) != length or any(value is None for value in labels):
        raise ValueError("fixed UCI comparison gap has an unavailable T4 label")
    values = tuple(_finite(value, "T4 label") for value in labels)
    scrubbed = replace(
        masked,
        targets=(None,) * length,
        label_available=(False,) * length,
    )
    # A synthetic dropout can hide T4 at start-1. The first projected feature
    # records its observable elapsed distance, so anchor only at that earlier row.
    first_feature = scrubbed.features[0]
    if first_feature.elapsed_steps is None or first_feature.preceding_t4_c is None:
        raise ValueError("fixed profile has no observed pre-gap T4 anchor")
    anchor_step = start - first_feature.elapsed_steps
    if not assignment.first_step <= anchor_step < start:
        raise ValueError("anchor escaped its chronological role")
    anchor = rows[anchor_step]
    projected = projector.project_gap(
        scrubbed,
        series_id=assignment.series_id,
        gap_start_step=start,
        assignment=assignment,
        anchor=anchor,
    )
    if (
        not isinstance(projected, ProjectedGap)
        or projected.split != role
        or len(projected.rows) != length
        or any(row is None for row in projected.rows)
    ):
        raise ValueError("projector returned an incomplete fixed-profile gap")
    baseline = compare_baselines(
        scrubbed,
        series_id=assignment.series_id,
        gap_start_step=start,
        assignment=assignment,
        anchor=anchor,
    )
    carry = tuple(item.carry_forward_prediction for item in baseline.estimates)
    neighbor = tuple(item.neighbor_change_prediction for item in baseline.estimates)
    if len(carry) != length or any(value is None for value in carry + neighbor):
        raise ValueError("fixed profile baseline unexpectedly abstained")
    return _GapWork(
        role,
        assignment.series_id,
        block,
        start,
        length,
        assignment,
        scrubbed,
        values,
        anchor,
        projected,
        tuple(_finite(value, "carry-forward prediction") for value in carry),
        tuple(_finite(value, "neighbor-change prediction") for value in neighbor),
        sum(item.neighbor_fallback for item in baseline.estimates),
        source_id,
    )


def _real_work(
    profile: object,
    role: str,
    assignments: dict[str, SplitAssignment],
    projector: object,
) -> tuple[_GapWork, ...]:
    return tuple(
        _make_gap(
            role=role,
            block=block,
            start=start,
            length=length,
            rows=profile.rows,
            assignment=assignments[role],
            projector=projector,
            source_id=f"uci374-indoor-v1:{role}:block{block}",
        )
        for scheduled_role, _, _, block, start, length, _ in _uci_schedule_v1()
        if scheduled_role == role
    )


def _synthetic_work(
    fixtures: tuple[Fixture, ...],
    assignments: tuple[SplitAssignment, ...],
    projector: object,
) -> tuple[_GapWork, ...]:
    by_id = {assignment.series_id: assignment for assignment in assignments}
    result = []
    for block, fixture in enumerate(fixtures):
        assignment = by_id[fixture.series_id]
        for start, length in _GAP_SHAPE:
            result.append(
                _make_gap(
                    role="train",
                    block=block,
                    start=start,
                    length=length,
                    rows=fixture.rows,
                    assignment=assignment,
                    projector=projector,
                    source_id=fixture.source_id,
                    fixture=fixture,
                )
            )
    return tuple(result)


def _scale_training_arm(
    name: str, gaps: tuple[_GapWork, ...], projector: object
) -> tuple[FeatureScaler, tuple[ScaledGap, ...]]:
    if len(gaps) != 9 or any(gap.role != "train" for gap in gaps):
        raise ValueError("each arm must fit its scaler on exactly nine train gaps")
    raw = tuple(gap.projected for gap in gaps)
    scaler = projector.fit_scaler(raw)
    if not isinstance(scaler, FeatureScaler):
        raise TypeError(f"{name} arm projector returned a malformed scaler")
    scaled = tuple(projector.transform(gap, scaler) for gap in raw)
    if any(
        not isinstance(item, ScaledGap)
        or item.split != "train"
        or len(item.rows) != len(gap.rows)
        or any(row is None for row in item.rows)
        for item, gap in zip(scaled, raw, strict=True)
    ):
        raise ValueError(f"{name} arm transform returned an incomplete gap")
    return scaler, scaled


def _transform_role(
    gaps: tuple[_GapWork, ...], scaler: FeatureScaler, projector: object
) -> tuple[ScaledGap, ...]:
    result = tuple(projector.transform(gap.projected, scaler) for gap in gaps)
    if any(
        not isinstance(item, ScaledGap)
        or item.split != gap.role
        or len(item.rows) != gap.length
        or any(row is None for row in item.rows)
        for item, gap in zip(result, gaps, strict=True)
    ):
        raise ValueError("projector returned malformed role-scaled rows")
    return result


def _train_data(
    gaps: tuple[_GapWork, ...], scaled: tuple[ScaledGap, ...]
) -> tuple[tuple[tuple[float, ...], ...], tuple[float, ...]]:
    rows = []
    residuals = []
    for gap, scaled_gap in zip(gaps, scaled, strict=True):
        for feature, scaled_row, target in zip(
            gap.example.features, scaled_gap.rows, gap.labels, strict=True
        ):
            if feature.preceding_t4_c is None or scaled_row is None:
                raise ValueError("train row has no observable anchor or feature")
            rows.append(tuple(_finite(value, "scaled feature") for value in scaled_row))
            residuals.append(target - feature.preceding_t4_c)
    if len(rows) != 153 or len(residuals) != 153:
        raise ValueError("each arm must contain 153 ordered train targets")
    return tuple(rows), tuple(_finite(value, "residual target") for value in residuals)


def _training_digest(gaps: tuple[_GapWork, ...]) -> str:
    """Hash raw eight-feature rows followed by residuals in fixed train order."""
    digest = hashlib.sha256()
    for gap in gaps:
        for feature, row, target in zip(
            gap.example.features, gap.projected.rows, gap.labels, strict=True
        ):
            if row is None or feature.preceding_t4_c is None:
                raise ValueError(
                    "training digest input has a missing feature or anchor"
                )
            digest.update(struct.pack("<9d", *row, target - feature.preceding_t4_c))
    return digest.hexdigest()


def _restore_final(attempt: object, plan: object) -> DenseNetwork:
    slots = attempt.checkpoints
    final = tuple(slot for slot in slots if slot.step == 256)
    if attempt.status != "success" or len(final) != 1:
        raise ValueError("only successful step-256 attempts can be restored")
    slot = final[0]
    if slot.parity != "pass" or slot.canonical_json_bytes != len(slot.document_json):
        raise ValueError("checkpoint parity or encoded length is invalid")
    if hashlib.sha256(slot.document_json).hexdigest() != slot.sha256:
        raise ValueError("checkpoint digest changed before restore")
    document = json.loads(
        slot.document_json,
        parse_constant=lambda value: (_ for _ in ()).throw(ValueError(value)),
    )
    if (
        type(document) is not dict
        or document.get("step") != 256
        or type(document.get("layers")) is not list
        or len(document["layers"]) != len(plan.widths) - 1
    ):
        raise ValueError("restored checkpoint differs from the fixed plan")
    for index, layer in enumerate(document["layers"]):
        if (
            type(layer) is not dict
            or type(layer.get("weights")) is not list
            or type(layer.get("biases")) is not list
            or layer.get("activation") != plan.activations[index]
            or len(layer["weights"]) != plan.widths[index]
            or len(layer["biases"]) != plan.widths[index + 1]
        ):
            raise ValueError("restored checkpoint topology differs from the plan")
    model = DenseNetwork.from_checkpoint(document)
    if not isinstance(model, DenseNetwork):
        raise TypeError("checkpoint restore did not produce a native model")
    return model


def _ordered_keys(gaps: tuple[_GapWork, ...]) -> tuple[tuple[str, int, int], ...]:
    return tuple(
        (gap.series_id, gap.start, offset)
        for gap in gaps
        for offset in range(gap.length)
    )


def _labels_by_key(gaps: tuple[_GapWork, ...]) -> dict[tuple[str, int, int], float]:
    return {
        (gap.series_id, gap.start, offset): value
        for gap in gaps
        for offset, value in enumerate(gap.labels)
    }


def _prediction_map(
    gaps: tuple[_GapWork, ...],
    scaled: tuple[ScaledGap, ...],
    model: DenseNetwork,
) -> dict[_Key, float]:
    predictions: dict[_Key, float] = {}
    for gap, scaled_gap in zip(gaps, scaled, strict=True):
        output = model.predict(
            [list(row) for row in scaled_gap.rows if row is not None]
        )
        if len(output) != gap.length:
            raise ValueError("candidate returned the wrong prediction count")
        for offset, predicted in enumerate(output):
            if len(predicted) != 1:
                raise ValueError("candidate must return one residual per row")
            anchor = gap.example.features[offset].preceding_t4_c
            if anchor is None:
                raise ValueError("evaluation row has no observed T4 anchor")
            predictions[(gap.series_id, gap.start, offset)] = anchor + _finite(
                predicted[0], "predicted residual"
            )
    if len(predictions) != 153:
        raise ValueError("candidate predictions do not cover all paired keys")
    return predictions


def _simple_map(gaps: tuple[_GapWork, ...], family: str) -> dict[_Key, float]:
    if family not in ("carry-forward", "neighbor-change"):
        raise ValueError("unknown simple rule")
    result = {}
    for gap in gaps:
        values = (
            gap.baseline_carry if family == "carry-forward" else gap.baseline_neighbor
        )
        result.update(
            ((gap.series_id, gap.start, offset), value)
            for offset, value in enumerate(values)
        )
    if len(result) != 153:
        raise ValueError("simple rule predictions do not cover all paired keys")
    return result


def _summary(
    scorer: object,
    split: Literal["validation", "test"],
    family: str,
    seed: int,
    keys: tuple[_Key, ...],
    errors: tuple[float, ...],
) -> ScoreSummary:
    from sensor_gap_comparison import ScoreInput, ScoreSummary

    if len(keys) != 153 or len(errors) != 153:
        raise ValueError("each score call must contain exactly 153 paired errors")
    request = ScoreInput(split, family, (seed,), tuple(keys), tuple(errors))
    result = scorer.score(request)
    if not isinstance(result, ScoreSummary) or type(result.count) is not int:
        raise TypeError("scorer must return a ScoreSummary")
    if result.count != 153:
        raise ValueError("scorer count must equal the 153 requested errors")
    mae = _finite(result.mae, "scorer MAE")
    p95 = _finite(result.p95, "scorer p95")
    if mae < 0 or p95 < 0:
        raise ValueError("scorer metrics must be nonnegative")
    return ScoreSummary(153, mae, p95)


def _nearest_rank(values: tuple[float, ...]) -> float:
    if not values:
        raise ValueError("nearest-rank p95 requires at least one value")
    ordered = sorted(values)
    return ordered[math.ceil(0.95 * len(ordered)) - 1]


def _record_score(
    split: Literal["validation", "test"],
    family: str,
    arm: str,
    seed: int,
    summary: ScoreSummary,
    gaps: tuple[_GapWork, ...],
    errors: tuple[tuple[float, ...], ...],
) -> UciScoreRecord:
    from sensor_gap_comparison import UciScoreRecord

    horizons = []
    for length in (3, 12, 36):
        values = tuple(
            error
            for gap, group in zip(gaps, errors, strict=True)
            if gap.length == length
            for error in group
        )
        horizons.append((length, _nearest_rank(values)))
    block_mae = []
    for block in range(3):
        values = tuple(
            error
            for gap, group in zip(gaps, errors, strict=True)
            if gap.block == block
            for error in group
        )
        block_mae.append((block, math.fsum(values) / len(values)))
    maes = tuple(value for _, value in block_mae)
    return UciScoreRecord(
        split,
        family,
        arm,
        seed,
        summary,
        tuple(horizons),
        tuple(block_mae),
        (min(maes), max(maes)),
    )


def _error_groups(
    gaps: tuple[_GapWork, ...], predictions: dict, labels: dict
) -> tuple[tuple[float, ...], ...]:
    result = []
    for gap in gaps:
        group = tuple(
            abs(
                predictions[(gap.series_id, gap.start, offset)]
                - labels[(gap.series_id, gap.start, offset)]
            )
            for offset in range(gap.length)
        )
        result.append(group)
    return tuple(result)


def _pooled(records: tuple[object, ...]) -> float:
    if len(records) != 3:
        raise ValueError("pooled family MAE requires all three fixed seeds")
    return math.fsum(record.summary.mae for record in records) / 3


def _family_eligible(
    arm: str,
    family: str,
    attempts_by_key: Mapping[tuple[str, str, int], CandidateAttempt],
) -> bool:
    return all(
        (attempt := attempts_by_key.get((arm, family, seed))) is not None
        and attempt.status == "success"
        for seed in _SEEDS
    )


def _check_budgets(attempts: tuple[object, ...]) -> tuple[int, int, int]:
    """Return completed MACs, encoded checkpoint bytes, and captured slots."""
    macs = sum(item.matrix_macs_lower for item in attempts)
    attempted_macs = sum(item.matrix_macs_upper for item in attempts)
    encoded_bytes = sum(
        slot.canonical_json_bytes for item in attempts for slot in item.checkpoints
    )
    slots = sum(len(item.checkpoints) for item in attempts)
    if any(item.attempted_updates > 256 for item in attempts):
        raise ValueError("attempt exceeded the fixed update budget")
    if (
        macs > _MAX_TRAIN_MACS
        or attempted_macs > _MAX_TRAIN_MACS
        or encoded_bytes > _MAX_CHECKPOINT_BYTES
        or slots > _MAX_CHECKPOINT_SLOTS
    ):
        raise ValueError("fixed training or checkpoint budget exceeded")
    return macs, encoded_bytes, slots


def _selection_key(family: str, arm: str, mae: float) -> tuple:
    parameter_count = {
        "carry-forward": 0,
        "neighbor-change": 0,
        "linear": 9,
        "tanh4": 41,
    }[family]
    return mae, parameter_count, family.encode("ascii"), arm.encode("ascii")


def _lock_validation(
    pooled: tuple[tuple[str, str, float], ...],
) -> tuple[str, str | None, str | None]:
    """Select only from validation summaries, before any test gap exists."""
    simple_options = tuple(
        _selection_key(family, arm, mae)
        for family, arm, mae in pooled
        if family in ("carry-forward", "neighbor-change", "linear")
    )
    if not simple_options:
        raise ValueError("no simple control survived validation")
    locked_key = min(simple_options)
    simple_family = locked_key[2].decode("ascii")
    simple_arm = None if locked_key[3] == b"shared" else locked_key[3].decode("ascii")
    tanh_options = tuple(item for item in pooled if item[0] == "tanh4")
    tanh_arm = (
        min(tanh_options, key=lambda item: _selection_key(item[0], item[1], item[2]))[1]
        if tanh_options
        else None
    )
    return simple_family, simple_arm, tanh_arm


def _paired_record(
    split: Literal["validation", "test"],
    family: str,
    arm: str,
    seed: int,
    candidate: dict[_Key, float],
    simple: dict[_Key, float],
    labels: dict[_Key, float],
    gaps: tuple[_GapWork, ...],
) -> UciPairedContrast:
    from sensor_gap_comparison import UciPairedContrast

    keys_in_order = _ordered_keys(gaps)
    expected_keys = set(keys_in_order)
    if (
        len(expected_keys) != len(keys_in_order)
        or set(candidate) != expected_keys
        or set(simple) != expected_keys
        or set(labels) != expected_keys
    ):
        raise ValueError("paired predictions and labels must have identical keys")

    def difference(key: _Key) -> float:
        target = labels[key]
        return abs(candidate[key] - target) - abs(simple[key] - target)

    differences = tuple(difference(key) for key in keys_in_order)
    by_horizon = []
    for length in (3, 12, 36):
        keys = tuple(
            (gap.series_id, gap.start, offset)
            for gap in gaps
            if gap.length == length
            for offset in range(gap.length)
        )
        by_horizon.append(
            (
                length,
                math.fsum(difference(key) for key in keys) / len(keys),
            )
        )
    by_block = []
    for block in range(3):
        keys = tuple(
            (gap.series_id, gap.start, offset)
            for gap in gaps
            if gap.block == block
            for offset in range(gap.length)
        )
        by_block.append((block, math.fsum(difference(key) for key in keys) / len(keys)))
    values = tuple(value for _, value in by_block)
    return UciPairedContrast(
        split,
        family,
        arm,
        seed,
        math.fsum(differences) / len(differences),
        tuple(by_horizon),
        tuple(by_block),
        (min(values), max(values)),
    )


def run_uci374_comparison_v1(
    csv_bytes: bytes,
    *,
    projector: object,
    candidate_factory: object,
    scorer: object,
) -> UciComparisonReport:
    """Run the fixed three-arm comparison on caller-supplied canonical bytes.

    Training uses the existing public cyclic trainer and its data-only step-256
    checkpoint. This runner only assembles rows, restores those checkpoints,
    scores frozen keys, and records the immutable comparison result.
    """
    _validate_collaborators(projector, candidate_factory, scorer)
    # The canonical loader owns source verification and chronology. An altered
    # member is rejected before any candidate factory call can happen.
    profile = load_uci374_indoor_v1(csv_bytes)
    return _run_profile(profile, projector, candidate_factory, scorer)


def run_uci374_development_artifact_v1(
    *,
    real_train_gaps: tuple[DevelopmentGapWork, ...],
    synthetic_train_gaps: tuple[DevelopmentGapWork, ...],
    validation_gaps: tuple[DevelopmentGapWork, ...],
    projector: object,
    candidate_factory: object,
    scorer: object,
    development_example: ArtifactDevelopmentExample,
    metadata: ArtifactExportMetadata,
) -> ArtifactExportState:
    """Produce one artifact state from caller-supplied owned train/validation gaps."""
    from sensor_gap_comparison import (
        ArtifactDevelopmentExample,
        ArtifactExportMetadata,
    )
    from sensor_gap_comparison.artifact_snapshot import snapshot_export_state

    _validate_owned_gap_roles(real_train_gaps, synthetic_train_gaps, validation_gaps)
    _validate_owned_gap_payloads(real_train_gaps, "train")
    _validate_owned_gap_payloads(synthetic_train_gaps, "train")
    _validate_owned_gap_payloads(validation_gaps, "validation")
    if type(development_example) is not ArtifactDevelopmentExample:
        raise TypeError("an explicit owned development example is required")
    if type(metadata) is not ArtifactExportMetadata:
        raise TypeError("explicit artifact metadata is required")
    if (
        not callable(getattr(projector, "fit_scaler", None))
        or not callable(getattr(projector, "transform", None))
        or not callable(getattr(candidate_factory, "create", None))
        or not callable(getattr(scorer, "score", None))
    ):
        raise TypeError("projector, candidate factory, and scorer are required")

    real_by_block = tuple(
        tuple(gap for gap in real_train_gaps if gap.block == block)
        for block in range(3)
    )
    synthetic_by_block = tuple(
        tuple(gap for gap in synthetic_train_gaps if gap.block == block)
        for block in range(3)
    )
    arm_gaps = {
        "real": real_train_gaps,
        "synthetic": synthetic_train_gaps,
        "mixed": real_by_block[0] + synthetic_by_block[1] + real_by_block[2],
    }
    arm_sources = {
        arm: tuple(dict.fromkeys(gap.source_id for gap in gaps))
        for arm, gaps in arm_gaps.items()
    }
    phase = _training_validation_phase(
        arm_gaps,
        arm_sources,
        validation_gaps,
        projector,
        candidate_factory,
        scorer,
    )
    return snapshot_export_state(
        attempts=phase.attempts,
        validation_scores=phase.validation_scores,
        arm_reports=phase.arm_reports,
        development_example=development_example,
        metadata=metadata,
    )


def prepare_uci374_development_gap_v1(
    *,
    role: str,
    block: int,
    start: int,
    length: int,
    rows: tuple[SensorRow, ...],
    source_id: str,
    projector: object,
) -> DevelopmentGapWork:
    """Prepare one owned development gap from caller-supplied synthetic rows."""
    if type(role) is not str or role not in ("train", "validation"):
        raise ValueError("role must be train or validation")
    if type(block) is not int or block not in range(3):
        raise ValueError("block must be an integer from zero through two")
    if type(length) is not int or length not in (3, 12, 36):
        raise ValueError("length must be one of the fixed gaps (3, 12, 36)")
    if type(start) is not int or start < 36 or start + length > 10000:
        raise ValueError("start and gap end are outside the development bounds")
    stop = start + length
    if type(rows) is not tuple or len(rows) != stop:
        raise ValueError("rows must contain exactly start plus length entries")
    if any(type(row) is not SensorRow for row in rows):
        raise TypeError("rows must contain exact SensorRow records")

    series_id = rows[0].series_id
    id_pattern = r"[A-Za-z0-9][A-Za-z0-9._-]{0,63}"
    if (
        type(series_id) is not str
        or re.fullmatch(id_pattern, series_id) is None
        or not series_id.startswith("owned-synthetic-")
        or type(source_id) is not str
        or re.fullmatch(id_pattern, source_id) is None
        or not source_id.startswith("owned-synthetic-")
    ):
        raise ValueError("series and source identities must be owned synthetic IDs")
    if any(
        row.series_id != series_id or type(row.step) is not int or row.step != index
        for index, row in enumerate(rows)
    ):
        raise ValueError("rows must be one contiguous zero-based owned series")
    if not callable(getattr(projector, "project_gap", None)):
        raise TypeError("projector must provide project_gap")

    assignment = SplitAssignment(
        series_id=series_id,
        group=role,
        first_step=0,
        stop_step=stop,
        valid_gap_start_min=36,
        valid_gap_start_max=stop - 3,
    )
    return _make_gap(
        role=role,
        block=block,
        start=start,
        length=length,
        rows=rows,
        assignment=assignment,
        projector=projector,
        source_id=source_id,
    )


def _validate_owned_gap_roles(
    real_train_gaps: tuple[DevelopmentGapWork, ...],
    synthetic_train_gaps: tuple[DevelopmentGapWork, ...],
    validation_gaps: tuple[DevelopmentGapWork, ...],
) -> None:
    groups = (
        (real_train_gaps, "nine owned train gaps"),
        (synthetic_train_gaps, "nine owned train gaps"),
        (validation_gaps, "nine owned validation gaps"),
    )
    for gaps, message in groups:
        if type(gaps) is not tuple or len(gaps) != 9:
            raise ValueError(f"each input must contain {message}")
        if any(type(gap) is not DevelopmentGapWork for gap in gaps):
            raise TypeError("owned gap inputs must be DevelopmentGapWork records")
    for gaps, expected_role in (
        (real_train_gaps, "train"),
        (synthetic_train_gaps, "train"),
        (validation_gaps, "validation"),
    ):
        if any(type(gap.role) is not str or gap.role != expected_role for gap in gaps):
            raise ValueError(f"owned gap roles must be {expected_role}")


def _validate_owned_gap_payloads(
    gaps: tuple[DevelopmentGapWork, ...], role: str
) -> None:
    expected = tuple((block, length) for block in range(3) for length in (3, 12, 36))
    seen_keys = set()
    for gap, (block, length) in zip(gaps, expected, strict=True):
        if (
            type(gap.series_id) is not str
            or not gap.series_id.startswith("owned-synthetic-")
            or type(gap.source_id) is not str
            or not gap.source_id.startswith("owned-synthetic-")
            or type(gap.block) is not int
            or gap.block != block
            or type(gap.length) is not int
            or gap.length != length
            or type(gap.start) is not int
            or gap.start < 36
            or gap.start + gap.length > 10000
            or type(gap.assignment) is not SplitAssignment
            or type(gap.example) is not MaskedExample
            or type(gap.projected) is not ProjectedGap
            or gap.projected.split != role
            or len(gap.projected.rows) != length
            or any(row is None for row in gap.projected.rows)
            or len(gap.labels) != length
            or len(gap.baseline_carry) != length
            or len(gap.baseline_neighbor) != length
            or type(gap.fallback_count) is not int
            or gap.fallback_count < 0
        ):
            raise ValueError("owned development gap has invalid fixed shape")
        key = (gap.series_id, gap.start, gap.length)
        if key in seen_keys:
            raise ValueError("owned development gap keys must be unique")
        seen_keys.add(key)
        if (
            type(gap.example.targets) is not tuple
            or any(value is not None for value in gap.example.targets)
            or type(gap.example.label_available) is not tuple
            or any(value is not False for value in gap.example.label_available)
            or len(gap.example.features) != length
            or gap.example.split != role
            or gap.example.gap_steps != length
            or gap.assignment.series_id != gap.series_id
            or gap.assignment.group != role
            or gap.assignment.first_step != 0
            or gap.assignment.stop_step != gap.start + length
            or not gap.assignment.valid_gap_start_min
            <= gap.start
            <= gap.assignment.valid_gap_start_max
        ):
            raise ValueError("owned development gap assignment or labels are invalid")
        if re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]{0,63}", gap.series_id) is None:
            raise ValueError("owned development series identity is malformed")


def _validate_collaborators(
    projector: object, candidate_factory: object, scorer: object
) -> None:
    if (
        not callable(getattr(projector, "project_gap", None))
        or not callable(getattr(projector, "fit_scaler", None))
        or not callable(getattr(projector, "transform", None))
        or not callable(getattr(candidate_factory, "create", None))
        or not callable(getattr(scorer, "score", None))
    ):
        raise TypeError("projector, candidate factory, and scorer are required")


def _training_validation_phase(
    arm_gaps: dict[str, tuple[DevelopmentGapWork, ...]],
    arm_sources: dict[str, tuple[str, ...]],
    validation: tuple[DevelopmentGapWork, ...],
    projector: object,
    candidate_factory: object,
    scorer: object,
) -> _TrainingValidationPhase:
    """Run the established train and validation phase exactly once."""
    from sensor_gap_comparison import (
        CandidatePlan,
        UciArmReport,
        UciCandidateAttempt,
        train_candidate,
    )

    scalers = {}
    scaled_train = {}
    scaled_validation = {}
    arm_reports = []
    training_rows = {}
    residual_targets = {}
    for arm in _ARMS:
        scaler, scaled = _scale_training_arm(arm, arm_gaps[arm], projector)
        scalers[arm] = scaler
        scaled_train[arm] = scaled
        scaled_validation[arm] = _transform_role(validation, scaler, projector)
        training_rows[arm], residual_targets[arm] = _train_data(arm_gaps[arm], scaled)
        arm_reports.append(
            UciArmReport(
                arm,
                arm_sources[arm],
                scaler,
                153,
                128,
                _training_digest(arm_gaps[arm]),
            )
        )

    attempts = []
    attempts_by_key = {}
    restored = {}
    score_records = []
    model_validation = {}
    candidate_plans = tuple(
        CandidatePlan("native", name, widths, activations, count, _SEEDS)
        for name, widths, activations, count in _CANDIDATES
    )
    # One fixed attempt per arm/family/seed; failures remain in the matrix.
    for arm in _ARMS:
        for plan in candidate_plans:
            for seed in _SEEDS:
                attempt = train_candidate(
                    plan,
                    seed,
                    training_rows[arm],
                    residual_targets[arm],
                    candidate_factory=candidate_factory,
                )
                attempts.append(UciCandidateAttempt(arm, attempt))
                attempts_by_key[(arm, plan.name, seed)] = attempt
                if attempt.status == "success":
                    model = _restore_final(attempt, plan)
                    restored[(arm, plan.name, seed)] = model
                    predictions = _prediction_map(
                        validation,
                        scaled_validation[arm],
                        model,
                    )
                    model_validation[(arm, plan.name, seed)] = predictions

    validation_keys = _ordered_keys(validation)
    validation_labels = _labels_by_key(validation)
    simple_validation = {
        family: _simple_map(validation, family)
        for family in ("carry-forward", "neighbor-change")
    }
    for family, predictions in simple_validation.items():
        errors = tuple(
            abs(predictions[key] - validation_labels[key]) for key in validation_keys
        )
        grouped = _error_groups(validation, predictions, validation_labels)
        for seed in _SEEDS:
            summary = _summary(
                scorer, "validation", family, seed, validation_keys, errors
            )
            score_records.append(
                _record_score(
                    "validation", family, "shared", seed, summary, validation, grouped
                )
            )

    family_records = {}
    for arm in _ARMS:
        for plan in candidate_plans:
            records = []
            for seed in _SEEDS:
                model_predictions = model_validation.get((arm, plan.name, seed))
                if model_predictions is None:
                    continue
                errors = tuple(
                    abs(model_predictions[key] - validation_labels[key])
                    for key in validation_keys
                )
                grouped = _error_groups(
                    validation, model_predictions, validation_labels
                )
                summary = _summary(
                    scorer,
                    "validation",
                    f"{plan.name}/{arm}",
                    seed,
                    validation_keys,
                    errors,
                )
                record = _record_score(
                    "validation",
                    plan.name,
                    arm,
                    seed,
                    summary,
                    validation,
                    grouped,
                )
                records.append(record)
                score_records.append(record)
            if len(records) == 3 and _family_eligible(arm, plan.name, attempts_by_key):
                family_records[(arm, plan.name)] = tuple(records)

    pooled = []
    for family in ("carry-forward", "neighbor-change"):
        records = tuple(
            item
            for item in score_records
            if item.family == family and item.split == "validation"
        )
        pooled.append((family, "shared", _pooled(records)))
    for (arm, family), records in family_records.items():
        pooled.append((family, arm, _pooled(records)))

    locked_simple_family, locked_simple_arm, locked_tanh4_arm = _lock_validation(
        tuple(pooled)
    )
    return _TrainingValidationPhase(
        scalers,
        tuple(arm_reports),
        tuple(attempts),
        restored,
        family_records,
        tuple(score_records),
        tuple(pooled),
        locked_simple_family,
        locked_simple_arm,
        locked_tanh4_arm,
    )


def _run_profile(
    profile: object,
    projector: object,
    candidate_factory: object,
    scorer: object,
) -> UciComparisonReport:
    """Private scheduling/evaluation path exercised with owned rows offline."""
    from sensor_gap_comparison import (
        UciComparisonReport,
        UciExampleTrace,
    )

    _validate_collaborators(projector, candidate_factory, scorer)
    assignments = _profile_assignments(profile)
    schedule = _uci_schedule_v1()
    if len(schedule) != 27:
        raise ValueError("fixed role schedule must contain 27 gaps")

    real_train = _real_work(profile, "train", assignments, projector)
    validation = _real_work(profile, "validation", assignments, projector)
    synthetic_fixtures, synthetic_assignments = _synthetic_fixtures()
    synthetic = _synthetic_work(synthetic_fixtures, synthetic_assignments, projector)
    if len(real_train) != 9 or len(validation) != 9 or len(synthetic) != 9:
        raise ValueError("fixed role and arm work must each contain nine gaps")
    real_by_block = tuple(
        tuple(gap for gap in real_train if gap.block == block) for block in range(3)
    )
    synthetic_by_block = tuple(
        tuple(gap for gap in synthetic if gap.block == block) for block in range(3)
    )
    arm_gaps = {
        "real": tuple(gap for block in real_by_block for gap in block),
        "synthetic": tuple(gap for block in synthetic_by_block for gap in block),
        "mixed": real_by_block[0] + synthetic_by_block[1] + real_by_block[2],
    }
    arm_sources = {
        arm: tuple(dict.fromkeys(gap.source_id for gap in gaps))
        for arm, gaps in arm_gaps.items()
    }

    phase = _training_validation_phase(
        arm_gaps, arm_sources, validation, projector, candidate_factory, scorer
    )
    scalers = phase.scalers
    arm_reports = phase.arm_reports
    attempts = phase.attempts
    restored = phase.restored
    family_records = phase.family_records
    score_records = list(phase.validation_scores)
    pooled = list(phase.pooled)
    locked_simple_family = phase.locked_simple_family
    locked_simple_arm = phase.locked_simple_arm
    locked_tanh4_arm = phase.locked_tanh4_arm
    # Freeze the complete test roster before calling _real_work for role=test.
    test_roster = ((locked_simple_family, locked_simple_arm),) + tuple(
        ("tanh4", arm) for arm in _ARMS if (arm, "tanh4") in family_records
    )
    test_work = _real_work(profile, "test", assignments, projector)
    test_keys = _ordered_keys(test_work)
    test_labels = _labels_by_key(test_work)
    test_scaled = {
        arm: _transform_role(test_work, scalers[arm], projector) for arm in _ARMS
    }
    simple_test = {
        family: _simple_map(test_work, family)
        for family in ("carry-forward", "neighbor-change")
    }
    test_records = []
    test_predictions = {}
    if locked_simple_family in simple_test:
        test_predictions[(locked_simple_family, "shared", None)] = simple_test[
            locked_simple_family
        ]
    else:
        for seed in _SEEDS:
            model = restored[(locked_simple_arm, "linear", seed)]
            test_predictions[("linear", locked_simple_arm, seed)] = _prediction_map(
                test_work,
                test_scaled[locked_simple_arm],
                model,
            )
    for family, arm in test_roster:
        if family == "tanh4":
            for seed in _SEEDS:
                model = restored[(arm, family, seed)]
                test_predictions[(family, arm, seed)] = _prediction_map(
                    test_work,
                    test_scaled[arm],
                    model,
                )

    simple_predictions = simple_test.get(locked_simple_family)
    for seed in _SEEDS:
        predictions = (
            simple_predictions
            if simple_predictions is not None
            else test_predictions[("linear", locked_simple_arm, seed)]
        )
        errors = tuple(abs(predictions[key] - test_labels[key]) for key in test_keys)
        grouped = _error_groups(test_work, predictions, test_labels)
        summary = _summary(
            scorer,
            "test",
            locked_simple_family,
            seed,
            test_keys,
            errors,
        )
        test_records.append(
            _record_score(
                "test",
                locked_simple_family,
                locked_simple_arm or "shared",
                seed,
                summary,
                test_work,
                grouped,
            )
        )

    paired = []
    if locked_simple_family == "linear":
        simple_by_seed = {
            seed: test_predictions[("linear", locked_simple_arm, seed)]
            for seed in _SEEDS
        }
    else:
        simple_by_seed = {seed: simple_predictions for seed in _SEEDS}
    for _, arm in tuple(item for item in test_roster if item[0] == "tanh4"):
        for seed in _SEEDS:
            predictions = test_predictions[("tanh4", arm, seed)]
            errors = tuple(
                abs(predictions[key] - test_labels[key]) for key in test_keys
            )
            grouped = _error_groups(test_work, predictions, test_labels)
            summary = _summary(scorer, "test", "tanh4", seed, test_keys, errors)
            test_records.append(
                _record_score("test", "tanh4", arm, seed, summary, test_work, grouped)
            )
            paired.append(
                _paired_record(
                    "test",
                    "tanh4",
                    arm,
                    seed,
                    predictions,
                    simple_by_seed[seed],
                    test_labels,
                    test_work,
                )
            )

    example = None
    if locked_tanh4_arm is not None:
        first_gap = test_work[0]
        key = (first_gap.series_id, first_gap.start, 0)
        estimate = test_predictions[("tanh4", locked_tanh4_arm, _SEEDS[0])][key]
        simple_estimate = simple_by_seed[_SEEDS[0]][key]
        measured = test_labels[key]
        anchor_t4 = first_gap.example.features[0].preceding_t4_c
        observed = first_gap.projected.rows[0]
        if anchor_t4 is None or observed is None:
            raise ValueError("fixed example trace has incomplete observed inputs")
        network_error = abs(estimate - measured)
        simple_error = abs(simple_estimate - measured)
        example = UciExampleTrace(
            key,
            first_gap.anchor.step,
            anchor_t4,
            observed,
            "tanh4",
            locked_tanh4_arm,
            _SEEDS[0],
            estimate - anchor_t4,
            estimate,
            measured,
            network_error,
            locked_simple_family,
            simple_estimate,
            simple_error,
            network_error - simple_error,
        )

    total_macs, checkpoint_bytes, _ = _check_budgets(
        tuple(item.attempt for item in attempts)
    )
    return UciComparisonReport(
        _SOURCE_IDENTITY,
        _PREPROCESSING_IDENTITY,
        schedule,
        profile.dataset_id,
        profile.member_name,
        profile.member_bytes,
        profile.member_sha256,
        profile.citation,
        profile.article_doi,
        profile.license_uri,
        profile.timezone,
        profile.transformation_notes,
        tuple(arm_reports),
        tuple(attempts),
        tuple(score_records),
        tuple(pooled),
        locked_simple_family,
        locked_simple_arm,
        locked_tanh4_arm,
        test_roster,
        tuple(test_records),
        tuple(paired),
        example,
        153,
        153,
        153,
        (("train", 153), ("validation", 153), ("test", 153)),
        (
            ("train", sum(item.fallback_count for item in real_train)),
            ("validation", sum(item.fallback_count for item in validation)),
            ("test", sum(item.fallback_count for item in test_work)),
        ),
        total_macs,
        checkpoint_bytes,
        ("host_runtime", "wall_clock", "rss", "field_quality", "release_rights"),
    )
