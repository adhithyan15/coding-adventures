"""Independent public contract checks; the caller supplies canonical bytes."""

import csv
import hashlib
import io
import struct
from datetime import datetime, timedelta

import pytest
from coding_adventures_test_bootstrap import for_all, gen_int

from sensor_gap_task import (
    IndoorProfile,
    load_uci374_indoor_v1,
    parse_fixture_csv,
    split_chronologically,
    task_manifest,
)

EXPECTED_MEMBER_SHA256 = (
    "2820bf712ad0275cb18b85a05250926100d8e65ebb9f4d2d016ca91ea152a25d"
)
EXPECTED_ARCHIVE_SHA256 = (
    "2fccf354445d886e7917620b0195db1f3e3e34d5a067a93b844694a4c561255a"
)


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
    assert profile.timezone == "UNKNOWN"
    assert profile.first_timestamp == "2016-01-11 17:00:00"
    assert profile.last_timestamp == "2016-03-11 16:50:00"
    assert (profile.source_row_start, profile.source_row_stop) == (0, 8640)
    assert len(profile.rows) == 8640
    assert tuple(row.step for row in profile.rows) == tuple(range(8640))

    # The caller bytes also pass an independent stdlib CSV/calendar oracle.
    source_rows = csv.reader(io.StringIO(csv_bytes.decode("utf-8")))
    assert tuple(next(source_rows)) == (
        "date",
        "Appliances",
        "lights",
        "T1",
        "RH_1",
        "T2",
        "RH_2",
        "T3",
        "RH_3",
        "T4",
        "RH_4",
        "T5",
        "RH_5",
        "T6",
        "RH_6",
        "T7",
        "RH_7",
        "T8",
        "RH_8",
        "T9",
        "RH_9",
        "T_out",
        "Press_mm_hg",
        "RH_out",
        "Windspeed",
        "Visibility",
        "Tdewpoint",
        "rv1",
        "rv2",
    )
    first_time = datetime.strptime("2016-01-11 17:00:00", "%Y-%m-%d %H:%M:%S")
    timestamp_digest = hashlib.sha256()
    for step in range(8640):
        record = next(source_rows)
        timestamp = record[0]
        expected = first_time + timedelta(seconds=step * 600)
        assert timestamp == expected.strftime("%Y-%m-%d %H:%M:%S")
        timestamp_digest.update(timestamp.encode("ascii"))
    assert timestamp_digest.hexdigest() == (
        "036a91db782e64fe13fc4f38d18d20abb4689df03a0ce6551d9c9ebdbb80f066"
    )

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
    channel_digest = hashlib.sha256()
    for row in profile.rows:
        channel_digest.update(struct.pack("<I", row.step))
        for cell in (*row.temperatures_c, *row.humidities_percent):
            if cell is None:
                channel_digest.update(b"\x00")
            else:
                channel_digest.update(b"\x01")
                channel_digest.update(struct.pack("<d", cell))
    assert channel_digest.hexdigest() == (
        "b7110edc8acdd52053a3a30a2fffed0824b4cd3033494036c4d3f63a4a931c89"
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


def test_existing_task_positive_controls() -> None:
    """The prior synthetic API keeps its established parsing and split rules."""
    manifest = task_manifest()
    header = ",".join(manifest.header)
    values = ["20.0"] * 18
    lines = [header]
    for step in range(100):
        lines.append(",".join(("existing-task", str(step), *values)))
    rows = parse_fixture_csv("\n".join(lines), manifest)
    assert len(rows) == 100
    assignments = split_chronologically(rows, manifest)
    assert tuple((a.group, a.first_step, a.stop_step) for a in assignments) == (
        ("train", 0, 60),
        ("validation", 60, 80),
        ("test", 80, 100),
    )


def _small_source_csv(
    first_timestamp: str = "2016-01-11 17:00:00",
    second_timestamp: str = "2016-01-11 17:10:00",
    *,
    changed_cell: str | None = None,
    changed_column: int = 3,
    wrong_width: int = 0,
) -> str:
    """Build two bounded parser rows without source files or global changes."""
    header = [
        "date",
        "Appliances",
        "lights",
        "T1",
        "RH_1",
        "T2",
        "RH_2",
        "T3",
        "RH_3",
        "T4",
        "RH_4",
        "T5",
        "RH_5",
        "T6",
        "RH_6",
        "T7",
        "RH_7",
        "T8",
        "RH_8",
        "T9",
        "RH_9",
        "T_out",
        "Press_mm_hg",
        "RH_out",
        "Windspeed",
        "Visibility",
        "Tdewpoint",
        "rv1",
        "rv2",
    ]

    def make_row(timestamp: str) -> list[str]:
        row = (
            [timestamp, "60", "30"]
            + ["20.0", "45.0"] * 9
            + [
                "6.6",
                "733.5",
                "92.0",
                "7.0",
                "63.0",
                "5.3",
                "13.2",
                "13.2",
            ]
        )
        assert len(row) == len(header) == 29
        return row

    rows = [make_row(first_timestamp), make_row(second_timestamp)]
    if changed_cell is not None:
        rows[0][changed_column] = changed_cell
    if wrong_width > 0:
        rows[0].extend([""] * wrong_width)
    elif wrong_width < 0:
        rows[0] = rows[0][:wrong_width]
    return "\n".join((",".join(header), *(",".join(row) for row in rows)))


def test_owned_csv_helper_controls() -> None:
    """Bounded controls cover source timestamp, width, finite and channel rules."""
    import pytest

    from sensor_gap_task.core import _parse_uci374_indoor_rows

    rows = _parse_uci374_indoor_rows(_small_source_csv(), row_limit=2)
    assert len(rows) == 2
    assert rows[0].temperatures_c[0] == 20.0
    assert rows[0].humidities_percent[0] == 45.0
    assert rows[0].temperatures_c[5] is None
    assert rows[0].humidities_percent[5] is None
    assert rows[0].temperatures_c[8] == 20.0
    assert rows[0].humidities_percent[8] == 45.0
    for malformed in (
        _small_source_csv(first_timestamp="2016-01-11 17:0x:00"),
        _small_source_csv(first_timestamp="2016-02-30 17:00:00"),
        _small_source_csv(first_timestamp="2016-01-11 17:10:00"),
        _small_source_csv(second_timestamp="2016-01-11 17:20:00"),
        _small_source_csv(changed_cell="nan"),
        _small_source_csv(changed_cell="1e999"),
        _small_source_csv(changed_cell="nan", changed_column=1),
        _small_source_csv().replace("T1,RH_1", "RH_1,T1", 1),
        _small_source_csv().replace(",20.0,45.0", ',20".0,45.0', 1),
        _small_source_csv(wrong_width=1),
        _small_source_csv(wrong_width=-1),
        _small_source_csv().replace(",20.0,45.0", ',"20.0,45.0', 1),
    ):
        with pytest.raises(ValueError):
            _parse_uci374_indoor_rows(malformed, row_limit=2)


def test_owned_csv_helper_accepts_quoted_crlf_rows() -> None:
    from sensor_gap_task.core import _parse_uci374_indoor_rows

    text = _small_source_csv()
    quoted = "\r\n".join(
        ",".join(f'"{cell}"' for cell in row.split(",")) for row in text.splitlines()
    )
    rows = _parse_uci374_indoor_rows(quoted, row_limit=2)
    assert tuple(row.step for row in rows) == (0, 1)
    assert rows[0].temperatures_c[0] == 20.0


def test_loader_rejects_wrong_type_size_length_and_digest() -> None:
    with pytest.raises(TypeError):
        load_uci374_indoor_v1(bytearray())  # type: ignore[arg-type]

    class HostileBytes(bytes):
        def __len__(self) -> int:
            raise AssertionError("subclass methods must not be trusted")

    with pytest.raises(TypeError):
        load_uci374_indoor_v1(HostileBytes(b"x"))
    with pytest.raises(ValueError, match="16 MiB"):
        load_uci374_indoor_v1(bytes(16 * 1024 * 1024 + 1))
    with pytest.raises(ValueError, match="length"):
        load_uci374_indoor_v1(b"x")
    with pytest.raises(ValueError, match="digest"):
        load_uci374_indoor_v1(bytes(11_979_363))


def test_owned_csv_helper_caps_text_and_row_limit() -> None:
    from sensor_gap_task.core import _parse_uci374_indoor_rows

    text = _small_source_csv()
    for row_limit in (0, 8_641, True):
        with pytest.raises((TypeError, ValueError)):
            _parse_uci374_indoor_rows(text, row_limit=row_limit)
    with pytest.raises(TypeError):
        _parse_uci374_indoor_rows(None, row_limit=2)  # type: ignore[arg-type]
    with pytest.raises(ValueError, match="characters"):
        _parse_uci374_indoor_rows("x" * (16 * 1024 * 1024 + 1), row_limit=2)
    with pytest.raises(ValueError, match="UTF-8"):
        _parse_uci374_indoor_rows("\ud800", row_limit=2)
    with pytest.raises(ValueError, match="record count"):
        _parse_uci374_indoor_rows("", row_limit=2)


def test_owned_csv_numeric_mapping_property() -> None:
    from sensor_gap_task.core import _parse_uci374_indoor_rows

    def maps_first_indoor_temperature(tenths: int) -> bool:
        value = f"{tenths / 10:.1f}"
        rows = _parse_uci374_indoor_rows(
            _small_source_csv(changed_cell=value), row_limit=2
        )
        return rows[0].temperatures_c[0] == float(value)

    result = for_all(
        maps_first_indoor_temperature, gen_int(-500, 600), count=40, seed=374
    )
    assert result.passed
    assert result.cases_run == 40


def test_owned_csv_header_mutation_fuzz_is_rejected() -> None:
    from coding_adventures_test_bootstrap.prng import SplitMix64

    from sensor_gap_task.core import _parse_uci374_indoor_rows

    source = _small_source_csv()
    header, data = source.split("\n", 1)
    prng = SplitMix64(374_23777)
    for _ in range(32):
        index = prng.bounded(len(header))
        replacement = "x" if header[index] != "x" else "y"
        changed_header = header[:index] + replacement + header[index + 1 :]
        with pytest.raises(ValueError):
            _parse_uci374_indoor_rows(changed_header + "\n" + data, row_limit=2)


def test_owned_csv_helper_validates_cells_after_retained_prefix() -> None:
    from sensor_gap_task.core import _parse_uci374_indoor_rows

    source_lines = _small_source_csv().splitlines()
    retained = _parse_uci374_indoor_rows("\n".join(source_lines), row_limit=2)
    assert len(retained) == 2

    valid_suffix_prefix = _parse_uci374_indoor_rows(
        "\n".join(source_lines), row_limit=1
    )
    assert len(valid_suffix_prefix) == 1
    assert valid_suffix_prefix[0].step == 0

    numeric_suffix = source_lines.copy()
    numeric_suffix[2] = numeric_suffix[2].replace(",20.0,45.0", ",nan,45.0", 1)
    with pytest.raises(ValueError, match="finite decimal"):
        _parse_uci374_indoor_rows("\n".join(numeric_suffix), row_limit=1)

    out_of_range_suffix = source_lines.copy()
    out_of_range_suffix[2] = out_of_range_suffix[2].replace(
        ",20.0,45.0", ",60.1,45.0", 1
    )
    with pytest.raises(ValueError, match="degrees Celsius"):
        _parse_uci374_indoor_rows("\n".join(out_of_range_suffix), row_limit=1)

    timestamp_suffix = source_lines.copy()
    timestamp_suffix[2] = timestamp_suffix[2].replace(
        "2016-01-11 17:10:00", "2016-01-11 17:20:00", 1
    )
    with pytest.raises(ValueError, match="600-second grid"):
        _parse_uci374_indoor_rows("\n".join(timestamp_suffix), row_limit=1)
