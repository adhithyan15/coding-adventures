"""Offline owned-row oracles for the fixed UCI comparison schedule."""

from __future__ import annotations

from sensor_gap_baseline import project_gap
from sensor_gap_task import SensorRow, SplitAssignment, mask_gap, task_manifest

from sensor_gap_comparison.uci import _uci_schedule_v1


def test_fixed_role_schedule_has_disjoint_gaps_and_expected_horizon_shape() -> None:
    rows = _uci_schedule_v1()
    expected = (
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

    assert rows == expected
    nominal_blocks = {
        "train": ((0, 1728), (1728, 3456), (3456, 5184)),
        "validation": ((5184, 5760), (5760, 6336), (6336, 6912)),
        "test": ((6912, 7488), (7488, 8064), (8064, 8640)),
    }
    for role, bounds in nominal_blocks.items():
        role_rows = tuple(row for row in rows if row[0] == role)
        assert len(role_rows) == 9
        horizon_counts = tuple(
            sum(row[5] == length for row in role_rows) for length in (3, 12, 36)
        )
        assert horizon_counts == (3, 3, 3)
        assert sum(row[5] for row in role_rows) == 153
        for block, (block_start, block_stop) in enumerate(bounds):
            block_rows = tuple(row for row in role_rows if row[3] == block)
            assert len(block_rows) == 3
            intervals = tuple((row[4] - 36, row[4] + row[5]) for row in block_rows)
            assert all(
                block_start <= start < stop <= block_stop
                for start, stop in intervals
            )
            assert all(
                left_stop <= right_start or right_stop <= left_start
                for index, (left_start, left_stop) in enumerate(intervals)
                for right_start, right_stop in intervals[index + 1 :]
            )


def test_owned_rows_keep_hidden_targets_out_of_projected_features() -> None:
    rows = tuple(
        SensorRow(
            "owned",
            step,
            tuple(20.0 + step / 1000 + room / 10 for room in range(9)),
            tuple(40.0 + step / 1000 + room / 10 for room in range(9)),
        )
        for step in range(200)
    )
    changed = list(rows)
    for step in range(36, 39):
        changed[step] = SensorRow(
            "owned",
            step,
            rows[step].temperatures_c[:3] + (55.0,) + rows[step].temperatures_c[4:],
            rows[step].humidities_percent[:3]
            + (99.0,)
            + rows[step].humidities_percent[4:],
        )
    assignment = SplitAssignment("owned", "train", 0, 200, 36, 197)
    original = mask_gap(rows, 36, 3, task_manifest(), assignment)
    perturbed = mask_gap(tuple(changed), 36, 3, task_manifest(), assignment)

    original_projection = project_gap(
        original, series_id="owned", gap_start_step=36, assignment=assignment
    )
    changed_projection = project_gap(
        perturbed, series_id="owned", gap_start_step=36, assignment=assignment
    )

    assert original_projection == changed_projection
    assert original.targets != perturbed.targets
    assert original.masked_channels == ("T4", "RH_4")
