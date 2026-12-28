"""Owned synthetic checks for the application artifact export edge."""

from __future__ import annotations

import hashlib

from sensor_gap_baseline import FeatureScaler
from sensor_gap_comparison import (
    ArtifactBaselineLock,
    ArtifactDatasetProvenance,
    ArtifactDevelopmentExample,
    ArtifactExportMetadata,
    ArtifactExportState,
    CandidateAttempt,
    CheckpointSlot,
    ScoreSummary,
    UciCandidateAttempt,
    UciScoreRecord,
    encode_artifact,
    export_artifact,
)
from sensor_gap_task import ModelFeatures, SensorRow

from sensor_gap_bench.artifact_export import export_to_sink

_SERIES = "owned-synthetic-export-edge"
_EXPECTED_ARTIFACT_SHA256 = (
    "7782270c47760fd889c7788eced54310737af53ab0f52aac069c362d097a092c"
)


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
        payload = encode_artifact(document)
        slots.append(
            CheckpointSlot(
                step,
                payload,
                hashlib.sha256(payload).hexdigest(),
                "pass",
                len(payload),
            )
        )
    return tuple(slots)


def _state(*, eligible: bool = True) -> ArtifactExportState:
    checkpoints = _checkpoint_slots()
    attempts = []
    scores = []
    for arm in ("real", "synthetic", "mixed"):
        for seed in (7, 17, 27):
            successful = eligible and arm == "real"
            attempt = CandidateAttempt(
                "tanh4",
                seed,
                "success" if successful else "failed",
                256 if successful else 0,
                256 if successful else 0,
                0,
                0,
                0,
                checkpoints if successful and seed == 7 else (),
                None,
                (),
            )
            attempts.append(UciCandidateAttempt(arm, attempt))
            if successful:
                scores.append(
                    UciScoreRecord(
                        "validation",
                        "tanh4",
                        arm,
                        seed,
                        ScoreSummary(153, 1.0 + seed / 100, 2.0 + seed / 100),
                        (),
                        (),
                        (0.0, 0.0),
                    )
                )

    anchor = SensorRow(
        _SERIES,
        47,
        (20.0, 20.0, 20.0, 20.0, 20.0, 20.0, 20.0, 20.0, 20.0),
        (40.0,) * 9,
    )
    features = tuple(
        ModelFeatures((20.0,) * 7 + (40.0,) * 7, 20.0, elapsed) for elapsed in (1, 2, 3)
    )
    example = ArtifactDevelopmentExample(_SERIES, 48, anchor, features)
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
    metadata = ArtifactExportMetadata("1" * 64, "2" * 64, provenance)
    return ArtifactExportState(
        tuple(attempts),
        tuple(scores),
        tuple(
            (arm, FeatureScaler((0.0,) * 8, (1.0,) * 8))
            for arm in ("real", "synthetic", "mixed")
        ),
        ArtifactBaselineLock("carry-forward", 1.5),
        example,
        metadata,
    )


def test_approved_export_sends_existing_canonical_bytes_and_digest_once():
    state = _state()
    expected = export_artifact(state)
    assert expected.artifact is not None
    calls = []
    authorizations = []
    events = []

    def authorize(metadata, example):
        authorizations.append((metadata, example))
        events.append("authorize")
        return metadata is state.metadata and example is state.development_example

    def sink(data, digest):
        events.append("sink")
        calls.append((data, digest))

    result = export_to_sink(
        state,
        authorize=authorize,
        sink=sink,
    )
    assert result == expected
    assert authorizations == [(state.metadata, state.development_example)]
    assert calls == [(expected.artifact.document_json, expected.artifact.sha256)]
    assert expected.artifact.sha256 == _EXPECTED_ARTIFACT_SHA256
    assert events == ["authorize", "sink"]


def test_denial_does_not_call_sink():
    state = _state()
    calls = []
    authorized_inputs = []

    def deny(metadata, example):
        authorized_inputs.append((metadata, example))
        return False

    try:
        export_to_sink(
            state,
            authorize=deny,
            sink=lambda data, digest: calls.append((data, digest)),
        )
    except PermissionError:
        pass
    else:
        raise AssertionError("denied artifact export must fail")
    assert authorized_inputs == [(state.metadata, state.development_example)]
    assert calls == []


def test_authorizer_and_sink_are_required_injected_callables():
    state = _state()
    calls = []
    for authorize, sink in (
        (None, lambda data, digest: calls.append((data, digest))),
        (lambda metadata, example: True, None),
    ):
        try:
            export_to_sink(state, authorize=authorize, sink=sink)
        except TypeError:
            pass
        else:
            raise AssertionError("missing export collaborator must fail")
    assert calls == []


def test_benchmark_only_result_does_not_authorize_or_emit():
    state = _state(eligible=False)
    calls = []

    def forbidden_authorizer(metadata, example):
        raise AssertionError("benchmark-only result must not authorize")

    result = export_to_sink(
        state,
        authorize=forbidden_authorizer,
        sink=lambda data, digest: calls.append((data, digest)),
    )
    assert result.status == "benchmark-only"
    assert result.artifact is None
    assert calls == []


def test_sink_failure_is_not_retried():
    state = _state()
    attempts = []

    def fail_once(data, digest):
        attempts.append((data, digest))
        raise OSError("owned sink failure")

    try:
        export_to_sink(state, authorize=lambda metadata, example: True, sink=fail_once)
    except OSError as error:
        assert str(error) == "owned sink failure"
    else:
        raise AssertionError("sink failure must propagate")
    assert len(attempts) == 1
