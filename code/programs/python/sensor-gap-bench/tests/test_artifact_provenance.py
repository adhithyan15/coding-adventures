"""Owned synthetic checks for caller-pinned build authorization."""

from __future__ import annotations

from dataclasses import replace

import pytest
from sensor_gap_comparison import (
    ArtifactDatasetProvenance,
    ArtifactDevelopmentExample,
    ArtifactExportMetadata,
)
from sensor_gap_task import ModelFeatures, SensorRow

from sensor_gap_bench.artifact_export import bind_build_authorizer

_SOURCE_PIN = "a" * 64
_WHEEL_PIN = "b" * 64


def _metadata(
    *, source: str = _SOURCE_PIN, wheel: str = _WHEEL_PIN
) -> ArtifactExportMetadata:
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
    return ArtifactExportMetadata(source, wheel, provenance)


def _example() -> ArtifactDevelopmentExample:
    series_id = "owned-synthetic-pinned-authorizer"
    anchor = SensorRow(series_id, 47, (20.0,) * 9, (40.0,) * 9)
    features = tuple(
        ModelFeatures((20.0,) * 7 + (40.0,) * 7, 20.0, elapsed) for elapsed in (1, 2, 3)
    )
    return ArtifactDevelopmentExample(series_id, 48, anchor, features)


def _bind(permission):
    return bind_build_authorizer(
        expected_source_sha256=_SOURCE_PIN,
        expected_wheel_sha256=_WHEEL_PIN,
        permission=permission,
    )


def _record_permission(calls):
    def permission(metadata, example):
        calls.append((metadata, example))
        return True

    return permission


def test_matching_build_pins_call_permission_with_exact_values_once():
    metadata = _metadata()
    example = _example()
    observed = []

    def permission(received_metadata, received_example):
        observed.append((received_metadata, received_example))
        return received_metadata is metadata and received_example is example

    authorize = _bind(permission)
    assert authorize(metadata, example) is True
    assert observed == [(metadata, example)]


@pytest.mark.parametrize(
    "metadata",
    (
        _metadata(source="c" * 64),
        _metadata(wheel="c" * 64),
    ),
)
def test_claim_mismatch_denies_before_permission(metadata):
    calls = []
    authorize = _bind(_record_permission(calls))
    assert authorize(metadata, _example()) is False
    assert calls == []


@pytest.mark.parametrize(
    "metadata",
    (
        _metadata(source="A" * 64),
        _metadata(wheel="B" * 64),
        _metadata(source="short"),
    ),
)
def test_malformed_claim_denies_before_permission(metadata):
    calls = []
    authorize = _bind(_record_permission(calls))
    assert authorize(metadata, _example()) is False
    assert calls == []


@pytest.mark.parametrize(
    "source_pin,wheel_pin",
    (
        ("A" * 64, _WHEEL_PIN),
        (_SOURCE_PIN[:-1], _WHEEL_PIN),
        (_SOURCE_PIN, 5),
    ),
)
def test_invalid_expected_pins_are_rejected_when_binding(source_pin, wheel_pin):
    with pytest.raises(ValueError, match="SHA-256"):
        bind_build_authorizer(
            expected_source_sha256=source_pin,
            expected_wheel_sha256=wheel_pin,
            permission=lambda metadata, example: True,
        )


def test_non_callable_permission_is_rejected_when_binding():
    with pytest.raises(TypeError, match="permission"):
        bind_build_authorizer(
            expected_source_sha256=_SOURCE_PIN,
            expected_wheel_sha256=_WHEEL_PIN,
            permission=None,
        )


@pytest.mark.parametrize("permission_result", (False, None, 1))
def test_only_literal_true_from_permission_authorizes(permission_result):
    authorize = _bind(lambda metadata, example: permission_result)
    assert authorize(_metadata(), _example()) is False


def test_invalid_metadata_type_denies_before_permission():
    calls = []
    authorize = _bind(lambda metadata, example: calls.append(metadata) or True)
    assert authorize(object(), _example()) is False
    assert calls == []


def test_invalid_metadata_claim_type_denies_before_permission():
    metadata = replace(_metadata(), source_sha256=object())
    calls = []
    authorize = _bind(lambda received, example: calls.append(received) or True)
    assert authorize(metadata, _example()) is False
    assert calls == []
