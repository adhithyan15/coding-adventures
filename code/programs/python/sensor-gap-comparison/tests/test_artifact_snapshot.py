"""Owned synthetic checks for the validation snapshot projection."""

from __future__ import annotations

import hashlib

from sensor_gap_baseline import FeatureScaler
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
from sensor_gap_task import ModelFeatures, SensorRow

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
    *, eligible: bool = True, neighbor_scores: tuple[float, float, float] = (0.0, 1.2, 1.5)
):
    selected_slots = _checkpoint_slots()
    attempts = []
    scores = []
    for family in ("linear", "tanh4"):
        for arm in _ARMS:
            for seed in _SEEDS:
                success = family == "tanh4" and eligible and arm in ("real", "synthetic")
                checkpoints = selected_slots if (success and arm == "real" and seed == 7) else ()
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
        if item.arm == arm and item.attempt.candidate_name == "tanh4" and item.attempt.seed == seed
    )
    selected = next(item for item in state.attempts if item.arm == "real" and item.attempt.seed == 7)
    assert selected.attempt.checkpoints is slots
    assert state.validation_scores == tuple(
        record for record in scores if record.family == "tanh4"
    )
    assert state.arm_scalers == tuple((arm, report.scaler) for arm, report in zip(_ARMS, reports, strict=True))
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
    assert state.baseline_lock.mae_c == 0.8


def test_no_eligible_tanh4_family_preserves_benchmark_only_fallback():
    state, *_ = _snapshot(eligible=False)
    result = export_artifact(state)
    assert result.status == "benchmark-only"
    assert result.artifact is None


def test_invalid_split_is_rejected_before_score_payload_fields():
    _, scores, _, example, metadata, _ = _snapshot_inputs()
    invalid = UciScoreRecord("train", object(), object(), object(), object(), (), (), ())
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
    invalid = UciScoreRecord("unknown", object(), object(), object(), object(), (), (), ())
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
