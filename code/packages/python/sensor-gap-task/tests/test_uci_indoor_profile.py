"""Independent public contract checks; the caller supplies canonical bytes."""

from sensor_gap_task import IndoorProfile, load_uci374_indoor_v1


EXPECTED_MEMBER_SHA256 = "2820bf712ad0275cb18b85a05250926100d8e65ebb9f4d2d016ca91ea152a25e"
EXPECTED_ARCHIVE_SHA256 = "2fccf354445d886e7917620b0195db1f3e3e34d5a067a93b844694a4c561255a"


def check_canonical_profile(csv_bytes: bytes) -> None:
    """Validate output against literals independent of the task splitter."""
    profile = load_uci374_indoor_v1(csv_bytes)
    assert isinstance(profile, IndoorProfile)
    assert profile.dataset_id == 374
    assert profile.member_name == "energydata_complete.csv"
    assert profile.member_bytes == 11_979_363
    assert profile.member_sha256 == EXPECTED_MEMBER_SHA256
    assert profile.archive_sha256 == EXPECTED_ARCHIVE_SHA256
    assert profile.citation == "Candanedo (2017), UCI DOI 10.24432/C5VC8G"
    assert profile.article_doi == "10.1016/j.enbuild.2017.01.083"
    assert profile.license_uri == "https://creativecommons.org/licenses/by/4.0/"
    assert profile.nominal_interval_seconds == 600
    assert profile.timezone == "unknown"
    assert (profile.source_row_start, profile.source_row_stop) == (0, 8640)
    assert len(profile.rows) == 8640
    assert tuple(row.step for row in profile.rows) == tuple(range(8640))

    # Literal source-row oracle: canonical decimals map to the room-index API.
    first = profile.rows[0]
    assert first.series_id == "uci374-indoor-v1"
    assert first.temperatures_c == (
        19.890000000000001,
        19.199999999999999,
        19.789999999999999,
        19.0,
        17.1666666666667,
        None,
        17.199999999999999,
        18.199999999999999,
        17.033333333333299,
    )
    assert first.humidities_percent == (
        47.596666666666700,
        44.789999999999999,
        44.729999999999997,
        45.566666666666698,
        55.200000000000003,
        None,
        41.626666666666701,
        48.899999999999999,
        45.530000000000001,
    )
    assert first.temperatures_c[3] == 19.0
    assert first.humidities_percent[3] == 45.566666666666698

    # Literal boundaries and purge starts, independently calculated from spec.
    assert tuple(
        (a.group, a.first_step, a.stop_step, a.valid_gap_start_min)
        for a in profile.assignments
    ) == (
        ("train", 0, 5184, 36),
        ("validation", 5184, 6912, 5220),
        ("test", 6912, 8640, 6948),
    )


def check_rejects_bad_member_identity(
    csv_bytes: bytes, truncated_bytes: bytes, oversized_bytes: bytes
) -> None:
    """The full member identity is checked before any CSV interpretation."""
    import pytest

    from sensor_gap_task import load_uci374_indoor_v1

    suffix_changed = csv_bytes[:-1] + bytes([csv_bytes[-1] ^ 1])
    for malformed in (suffix_changed, truncated_bytes):
        with pytest.raises(ValueError):
            load_uci374_indoor_v1(malformed)
    with pytest.raises(ValueError):
        load_uci374_indoor_v1(oversized_bytes)
