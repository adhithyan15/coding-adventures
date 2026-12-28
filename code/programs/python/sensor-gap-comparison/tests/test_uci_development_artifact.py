"""Owned development-gap checks for the held-out-free artifact producer."""

from __future__ import annotations

from dataclasses import replace

import pytest
from sensor_gap_baseline import FeatureScaler, ProjectedGap, ScaledGap
from sensor_gap_task import MaskedExample, ModelFeatures, SensorRow, SplitAssignment

from sensor_gap_comparison import (
    ArtifactDatasetProvenance,
    ArtifactDevelopmentExample,
    ArtifactExportMetadata,
    DevelopmentGapWork,
    export_artifact,
    run_uci374_development_artifact_v1,
)

_ARMS = ("real", "synthetic")
_BLOCKS = (0, 1, 2)
_LENGTHS = (3, 12, 36)


def _gap(role: str, arm: str, block: int, length: int) -> DevelopmentGapWork:
    series_id = f"owned-synthetic-{role}-{arm}-b{block}-l{length}"
    start = 48 + block * 100 + _LENGTHS.index(length) * 40
    assignment = SplitAssignment(series_id, role, 0, start + length, 0, start)
    features = tuple(
        ModelFeatures((20.0,) * 7 + (40.0,) * 7, 20.0, offset + 1)
        for offset in range(length)
    )
    labels = tuple(20.0 + offset / 100 for offset in range(length))
    example = MaskedExample(
        features,
        (None,) * length,
        (False,) * length,
        ("T4", "RH_4"),
        role,
        length,
    )
    marker = float((1 if arm == "real" else 2) * 10 + block)
    rows = tuple((marker, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0) for _ in range(length))
    projected = ProjectedGap(role, rows)
    anchor = SensorRow(series_id, start - 1, (20.0,) * 9, (40.0,) * 9)
    return DevelopmentGapWork(
        role,
        series_id,
        block,
        start,
        length,
        assignment,
        example,
        labels,
        anchor,
        projected,
        (20.0,) * length,
        (21.0,) * length,
        0,
        f"owned-synthetic-{arm}-b{block}",
    )


def _inputs():
    real_train = tuple(
        _gap("train", "real", block, length) for block in _BLOCKS for length in _LENGTHS
    )
    synthetic_train = tuple(
        _gap("train", "synthetic", block, length)
        for block in _BLOCKS
        for length in _LENGTHS
    )
    validation = tuple(
        _gap("validation", "validation", block, length)
        for block in _BLOCKS
        for length in _LENGTHS
    )
    series_id = "owned-synthetic-export-example"
    anchor = SensorRow(series_id, 47, (20.0,) * 9, (40.0,) * 9)
    example = ArtifactDevelopmentExample(
        series_id,
        48,
        anchor,
        tuple(
            ModelFeatures((20.0,) * 7 + (40.0,) * 7, 20.0, offset + 1)
            for offset in range(3)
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
    return real_train, synthetic_train, validation, example, metadata


class _Projector:
    def __init__(self):
        self.fit_inputs = []
        self.transforms = []

    def fit_scaler(self, gaps):
        self.fit_inputs.append(gaps)
        return FeatureScaler((0.0,) * 8, (1.0,) * 8)

    def transform(self, gap, scaler):
        self.transforms.append((gap, scaler))
        return ScaledGap(gap.split, gap.rows)


class _FailingFactory:
    def __init__(self):
        self.calls = []

    def create(self, plan, seed):
        self.calls.append((plan.name, seed))
        raise RuntimeError("owned synthetic factory control")


class _Scorer:
    def __init__(self):
        self.requests = []

    def score(self, request):
        from sensor_gap_comparison import ScoreSummary

        self.requests.append(request)
        return ScoreSummary(153, 0.5, 0.75)


def _run(
    real_train,
    synthetic_train,
    validation,
    example,
    metadata,
    projector,
    factory,
    scorer,
):
    return run_uci374_development_artifact_v1(
        real_train_gaps=real_train,
        synthetic_train_gaps=synthetic_train,
        validation_gaps=validation,
        projector=projector,
        candidate_factory=factory,
        scorer=scorer,
        development_example=example,
        metadata=metadata,
    )


def test_producer_runs_owned_train_validation_phase_once_and_returns_snapshot():
    real_train, synthetic_train, validation, example, metadata = _inputs()
    projector = _Projector()
    factory = _FailingFactory()
    scorer = _Scorer()
    state = _run(
        real_train,
        synthetic_train,
        validation,
        example,
        metadata,
        projector,
        factory,
        scorer,
    )

    assert len(projector.fit_inputs) == 3
    assert len(projector.transforms) == 54
    assert len(factory.calls) == 18
    assert len(scorer.requests) == 6
    assert {request.split for request in scorer.requests} == {"validation"}
    assert {request.family for request in scorer.requests} == {
        "carry-forward",
        "neighbor-change",
    }
    assert len(state.attempts) == 9
    assert all(item.attempt.status == "failed" for item in state.attempts)
    assert state.validation_scores == ()
    assert state.baseline_lock.family == "carry-forward"
    assert state.baseline_lock.mae_c == 0.5
    assert state.development_example is example
    assert state.metadata is metadata
    assert export_artifact(state).status == "benchmark-only"

    mixed = projector.fit_inputs[2]
    mixed_block_markers = tuple(mixed[index].rows[0][0] for index in (0, 3, 6))
    assert mixed_block_markers == (10.0, 21.0, 12.0)


def test_role_gate_rejects_before_calling_any_collaborator():
    real_train, synthetic_train, validation, example, metadata = _inputs()
    invalid = replace(
        real_train[0], role="unknown", series_id=object(), source_id=object()
    )
    projector = _Projector()
    factory = _FailingFactory()
    scorer = _Scorer()
    with pytest.raises(ValueError, match="train"):
        _run(
            (invalid, *real_train[1:]),
            synthetic_train,
            validation,
            example,
            metadata,
            projector,
            factory,
            scorer,
        )
    assert projector.fit_inputs == []
    assert projector.transforms == []
    assert factory.calls == []
    assert scorer.requests == []


def test_input_shape_requires_fixed_owned_gap_counts():
    real_train, synthetic_train, validation, example, metadata = _inputs()
    projector = _Projector()
    factory = _FailingFactory()
    scorer = _Scorer()
    with pytest.raises(ValueError, match="nine owned train gaps"):
        _run(
            real_train[:-1],
            synthetic_train,
            validation,
            example,
            metadata,
            projector,
            factory,
            scorer,
        )
    assert projector.fit_inputs == []
    assert factory.calls == []
    assert scorer.requests == []
