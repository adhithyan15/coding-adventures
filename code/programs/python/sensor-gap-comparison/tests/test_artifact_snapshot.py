"""Owned synthetic checks for the validation snapshot projection."""

from __future__ import annotations

import hashlib
from dataclasses import replace
from math import nan
from sys import float_info

import pytest
from sensor_gap_baseline import FeatureScaler
from sensor_gap_task import ModelFeatures, SensorRow

from sensor_gap_comparison import (
    ArtifactDatasetProvenance,
    ArtifactDevelopmentExample,
    ArtifactExportMetadata,
    CandidateAttempt,
    CheckpointSlot,
    ScoreSummary,
    UciArmReport,
    UciCandidateAttempt,
    UciScoreRecord,
    encode_artifact,
    export_artifact,
)
from sensor_gap_comparison.artifact_snapshot import snapshot_export_state

_ARMS = ("real", "synthetic", "mixed")
_SEEDS = (7, 17, 27)
_SERIES = "owned-synthetic-snapshot"


def _checkpoint_slots() -> tuple[CheckpointSlot, ...]:
    slots = []
    for step in (0, 128, 256):
        document = {
            "format": "coding-adventures-dense",
            "version": 1,
            "step": step,
            "layers": [
                {
                    "activation": "tanh",
                    "weights": [[0.0] * 4 for _ in range(8)],
                    "biases": [0.0] * 4,
                },
                {
                    "activation": "linear",
                    "weights": [[0.0] for _ in range(4)],
                    "biases": [0.0],
                },
            ],
        }
        data = encode_artifact(document)
        slots.append(
            CheckpointSlot(
                step,
                data,
                hashlib.sha256(data).hexdigest(),
                "pass",
                len(data),
            )
        )
    return tuple(slots)


def _snapshot_inputs(
    *,
    eligible: bool = True,
    neighbor_scores: tuple[float, float, float] = (0.0, 1.2, 1.5),
):
    selected_slots = _checkpoint_slots()
    attempts = []
    scores = []
    for family in ("linear", "tanh4"):
        for arm in _ARMS:
            for seed in _SEEDS:
                success = (
                    family == "tanh4" and eligible and arm in ("real", "synthetic")
                )
                checkpoints = (
                    selected_slots if success and arm == "real" and seed == 7 else ()
                )
                attempts.append(
                    UciCandidateAttempt(
                        arm,
                        CandidateAttempt(
                            family,
                            seed,
                            "success" if success else "failed",
                            256 if success else 0,
                            256 if success else 0,
                            0,
                            0,
                            0,
                            checkpoints,
                            None,
                            (),
                        ),
                    )
                )
                if success:
                    score = 0.5 + (seed - 7) / 100 if arm == "real" else 0.9
                    scores.append(
                        UciScoreRecord(
                            "validation",
                            family,
                            arm,
                            seed,
                            ScoreSummary(153, score, score + 0.1),
                            (),
                            (),
                            (0.0, 0.0),
                        )
                    )

    for family, values in (
        ("carry-forward", (0.9, 0.9, 0.9)),
        ("neighbor-change", neighbor_scores),
    ):
        for seed, score in zip(_SEEDS, values, strict=True):
            scores.append(
                UciScoreRecord(
                    "validation",
                    family,
                    "shared",
                    seed,
                    ScoreSummary(153, score, score + 0.1),
                    (),
                    (),
                    (0.0, 0.0),
                )
            )

    reports = tuple(
        UciArmReport(
            arm,
            (f"owned-synthetic-{arm}",),
            FeatureScaler((0.0,) * 8, (1.0,) * 8),
            153,
            128,
            str(index) * 64,
        )
        for index, arm in enumerate(_ARMS, start=1)
    )
    anchor = SensorRow(
        _SERIES,
        47,
        (20.0,) * 9,
        (40.0,) * 9,
    )
    example = ArtifactDevelopmentExample(
        _SERIES,
        48,
        anchor,
        tuple(
            ModelFeatures((20.0,) * 7 + (40.0,) * 7, 20.0, elapsed)
            for elapsed in (1, 2, 3)
        ),
    )
    provenance = ArtifactDatasetProvenance(
        374,
        "energydata_complete.csv",
        11_979_363,
        "2820bf712ad0275cb18b85a05250926100d8e65ebb9f4d2d016ca91ea152a25d",
        "2fccf354445d886e7917620b0195db1f3e3e34d5a067a93b844694a4c561255a",
        "Candanedo (2017), UCI DOI 10.24432/C5VC8G",
        "10.1016/j.enbuild.2017.01.083",
        "https://archive.ics.uci.edu/dataset/374/appliances+energy+prediction",
        "https://creativecommons.org/licenses/by/4.0/",
        "UNKNOWN",
        (
            "Canonical CSV member bytes verified before parsing.",
            "Loaded source rows [0, 8640) in original order without rounding.",
            "Excluded outdoor T6 and RH_6 from indoor sensor rows.",
            "Excluded weather, appliance and lights columns from task features.",
            "Source timestamps are naive text; timezone is unknown.",
        ),
    )
    metadata = ArtifactExportMetadata("a" * 64, "b" * 64, provenance)
    return tuple(attempts), tuple(scores), reports, example, metadata, selected_slots


def _snapshot(**options):
    attempts, scores, reports, example, metadata, slots = _snapshot_inputs(**options)
    state = snapshot_export_state(
        attempts=attempts,
        validation_scores=scores,
        arm_reports=reports,
        development_example=example,
        metadata=metadata,
    )
    return state, attempts, scores, reports, example, metadata, slots


def test_projection_preserves_tanh4_objects_and_pools_simple_controls():
    state, attempts, scores, reports, example, metadata, slots = _snapshot()
    assert state.attempts == tuple(
        item
        for arm in _ARMS
        for seed in _SEEDS
        for item in attempts
        if (
            item.arm == arm
            and item.attempt.candidate_name == "tanh4"
            and item.attempt.seed == seed
        )
    )
    selected = next(
        item for item in state.attempts if item.arm == "real" and item.attempt.seed == 7
    )
    assert selected.attempt.checkpoints is slots
    assert state.validation_scores == tuple(
        record for record in scores if record.family == "tanh4"
    )
    assert state.arm_scalers == tuple(
        (arm, report.scaler) for arm, report in zip(_ARMS, reports, strict=True)
    )
    assert state.development_example is example
    assert state.metadata is metadata
    assert state.baseline_lock.family == "carry-forward"
    assert state.baseline_lock.mae_c == 0.9
    exported = export_artifact(state)
    assert exported.status == "exported"
    assert exported.selected_arm == "real"
    assert exported.specimen_mae_c == 0.5
    assert exported.family_mean_mae_c == 0.6


def test_stronger_pooled_neighbor_control_becomes_baseline_lock():
    state, *_ = _snapshot(neighbor_scores=(0.0, 1.2, 1.2))
    assert state.baseline_lock.family == "neighbor-change"
    assert abs(state.baseline_lock.mae_c - 0.8) < 1e-15


def test_snapshot_locks_exact_mean_when_shared_sums_overflow():
    unit = float.fromhex("0x1p+1023")
    attempts, scores, reports, example, metadata, _ = _snapshot_inputs(
        neighbor_scores=(unit, unit, unit / 2)
    )
    # The integer MAE is admitted and rounds to unit as binary64.
    carry = 2**1023 + 1
    scores = tuple(
        replace(record, summary=ScoreSummary(153, carry, unit))
        if record.family == "carry-forward"
        else record
        for record in scores
    )
    state = snapshot_export_state(
        attempts=attempts,
        validation_scores=scores,
        arm_reports=reports,
        development_example=example,
        metadata=metadata,
    )
    assert state.baseline_lock.family == "neighbor-change"
    assert state.baseline_lock.mae_c.hex() == "0x1.aaaaaaaaaaaabp+1022"


def test_snapshot_preserves_winner_when_losing_model_sum_overflows():
    ordinary, attempts, scores, reports, example, metadata, _ = _snapshot()
    scores = tuple(
        replace(
            record,
            summary=ScoreSummary(153, float_info.max, float_info.max),
        )
        if record.family == "tanh4" and record.arm == "synthetic"
        else record
        for record in scores
    )
    state = snapshot_export_state(
        attempts=attempts,
        validation_scores=scores,
        arm_reports=reports,
        development_example=example,
        metadata=metadata,
    )
    assert state.baseline_lock == ordinary.baseline_lock
    projected = tuple(record for record in scores if record.family == "tanh4")
    assert all(
        actual is expected
        for actual, expected in zip(state.validation_scores, projected, strict=True)
    )
    assert export_artifact(state) == export_artifact(ordinary)


def test_no_eligible_tanh4_family_preserves_benchmark_only_fallback():
    state, *_ = _snapshot(eligible=False)
    result = export_artifact(state)
    assert result.status == "benchmark-only"
    assert result.artifact is None


def test_invalid_split_is_rejected_before_score_payload_fields():
    _, scores, _, example, metadata, _ = _snapshot_inputs()
    invalid = UciScoreRecord(
        "train", object(), object(), object(), object(), (), (), ()
    )
    with_invalid = (invalid, *scores)
    try:
        snapshot_export_state(
            attempts=(),
            validation_scores=with_invalid,
            arm_reports=(),
            development_example=example,
            metadata=metadata,
        )
    except ValueError as error:
        assert "validation" in str(error)
    else:
        raise AssertionError("non-validation role must be rejected first")


def test_unknown_split_tag_is_rejected_before_score_payload_fields():
    _, scores, reports, example, metadata, _ = _snapshot_inputs()
    invalid = UciScoreRecord(
        "unknown", object(), object(), object(), object(), (), (), ()
    )
    try:
        snapshot_export_state(
            attempts=(),
            validation_scores=(invalid, *scores),
            arm_reports=reports,
            development_example=example,
            metadata=metadata,
        )
    except ValueError as error:
        assert "validation" in str(error)
    else:
        raise AssertionError("unknown role must be rejected first")


def test_score_tuple_over_fixed_bound_is_rejected():
    _, scores, reports, example, metadata, _ = _snapshot_inputs()
    oversized = (*scores, *scores, *scores[:1])
    try:
        snapshot_export_state(
            attempts=(),
            validation_scores=oversized,
            arm_reports=reports,
            development_example=example,
            metadata=metadata,
        )
    except ValueError as error:
        assert "24" in str(error)
    else:
        raise AssertionError("oversized validation score tuple must be rejected")


def test_wrong_attempt_tuple_type_and_length_are_rejected():
    attempts, scores, reports, example, metadata, _ = _snapshot_inputs()
    with pytest.raises(ValueError, match="18-attempt"):
        snapshot_export_state(
            attempts=list(attempts),
            validation_scores=scores,
            arm_reports=reports,
            development_example=example,
            metadata=metadata,
        )
    with pytest.raises(ValueError, match="18-attempt"):
        snapshot_export_state(
            attempts=attempts[:-1],
            validation_scores=scores,
            arm_reports=reports,
            development_example=example,
            metadata=metadata,
        )
    with pytest.raises(ValueError, match="validation score tuple"):
        snapshot_export_state(
            attempts=attempts,
            validation_scores=list(scores),
            arm_reports=reports,
            development_example=example,
            metadata=metadata,
        )


def test_attempt_identity_type_and_duplicate_boundaries_are_rejected():
    attempts, scores, reports, example, metadata, _ = _snapshot_inputs()
    malformed_attempts = (
        (object(), *attempts[1:]),
        (replace(attempts[0], arm="unknown-arm"), *attempts[1:]),
        (replace(attempts[0], attempt=object()), *attempts[1:]),
        (
            replace(
                attempts[0],
                attempt=replace(attempts[0].attempt, candidate_name="unknown-family"),
            ),
            *attempts[1:],
        ),
        (
            replace(attempts[0], attempt=replace(attempts[0].attempt, seed=True)),
            *attempts[1:],
        ),
        (
            replace(
                attempts[0], attempt=replace(attempts[0].attempt, status="pending")
            ),
            *attempts[1:],
        ),
        (*attempts[:-1], attempts[0]),
    )
    for invalid in malformed_attempts:
        with pytest.raises(ValueError):
            snapshot_export_state(
                attempts=invalid,
                validation_scores=scores,
                arm_reports=reports,
                development_example=example,
                metadata=metadata,
            )


def test_score_identity_summary_duplicate_and_failed_attempts_are_rejected():
    attempts, scores, reports, example, metadata, _ = _snapshot_inputs()
    examples = (
        (object(), *scores[1:]),
        (replace(scores[0], family="unknown-family"), *scores[1:]),
        (replace(scores[0], seed=True), *scores[1:]),
        (replace(scores[0], summary=object()), *scores[1:]),
        (
            replace(scores[0], summary=ScoreSummary(152, scores[0].summary.mae, 1.0)),
            *scores[1:],
        ),
        (*scores, scores[0]),
    )
    for invalid in examples:
        with pytest.raises((TypeError, ValueError)):
            snapshot_export_state(
                attempts=attempts,
                validation_scores=invalid,
                arm_reports=reports,
                development_example=example,
                metadata=metadata,
            )

    bad_simple_arm = (replace(scores[-1], arm="real"), *scores[:-1])
    with pytest.raises(ValueError, match="shared arm"):
        snapshot_export_state(
            attempts=attempts,
            validation_scores=bad_simple_arm,
            arm_reports=reports,
            development_example=example,
            metadata=metadata,
        )

    model_record = next(record for record in scores if record.family == "tanh4")
    bad_model_arm = tuple(
        replace(record, arm="unknown-arm") if record is model_record else record
        for record in scores
    )
    with pytest.raises(ValueError, match="model validation score arm"):
        snapshot_export_state(
            attempts=attempts,
            validation_scores=bad_model_arm,
            arm_reports=reports,
            development_example=example,
            metadata=metadata,
        )

    failed_score = UciScoreRecord(
        "validation",
        "linear",
        "real",
        7,
        ScoreSummary(153, 0.5, 0.6),
        (),
        (),
        (0.0, 0.0),
    )
    with pytest.raises(ValueError, match="failed attempts"):
        snapshot_export_state(
            attempts=attempts,
            validation_scores=(*scores, failed_score),
            arm_reports=reports,
            development_example=example,
            metadata=metadata,
        )


@pytest.mark.parametrize("metric", (-0.1, nan, True, 10**400))
def test_nonfinite_negative_boolean_and_overflow_metrics_are_rejected(metric):
    attempts, scores, reports, example, metadata, _ = _snapshot_inputs()
    invalid = (
        replace(
            scores[0],
            summary=ScoreSummary(153, metric, 1.0),
        ),
        *scores[1:],
    )
    with pytest.raises(ValueError):
        snapshot_export_state(
            attempts=attempts,
            validation_scores=invalid,
            arm_reports=reports,
            development_example=example,
            metadata=metadata,
        )


def test_incomplete_shared_lock_and_model_score_matrix_are_rejected():
    attempts, scores, reports, example, metadata, _ = _snapshot_inputs()
    missing_simple = tuple(
        record
        for record in scores
        if not (record.family == "carry-forward" and record.seed == 7)
    )
    with pytest.raises(ValueError, match="all three shared simple controls"):
        snapshot_export_state(
            attempts=attempts,
            validation_scores=missing_simple,
            arm_reports=reports,
            development_example=example,
            metadata=metadata,
        )

    missing_model = tuple(
        record
        for record in scores
        if not (record.family == "tanh4" and record.arm == "real" and record.seed == 7)
    )
    with pytest.raises(ValueError, match="match successful attempts"):
        snapshot_export_state(
            attempts=attempts,
            validation_scores=missing_model,
            arm_reports=reports,
            development_example=example,
            metadata=metadata,
        )


def test_arm_report_example_and_metadata_types_are_required():
    attempts, scores, reports, example, metadata, _ = _snapshot_inputs()
    for invalid_reports in (
        reports[:-1],
        (object(), *reports[1:]),
        (replace(reports[0], name="unknown-arm"), *reports[1:]),
        (
            replace(reports[0], scaler=object()),
            *reports[1:],
        ),
    ):
        with pytest.raises(ValueError):
            snapshot_export_state(
                attempts=attempts,
                validation_scores=scores,
                arm_reports=invalid_reports,
                development_example=example,
                metadata=metadata,
            )
    with pytest.raises(TypeError, match="development example"):
        snapshot_export_state(
            attempts=attempts,
            validation_scores=scores,
            arm_reports=reports,
            development_example=object(),
            metadata=metadata,
        )
    with pytest.raises(TypeError, match="metadata"):
        snapshot_export_state(
            attempts=attempts,
            validation_scores=scores,
            arm_reports=reports,
            development_example=example,
            metadata=object(),
        )
