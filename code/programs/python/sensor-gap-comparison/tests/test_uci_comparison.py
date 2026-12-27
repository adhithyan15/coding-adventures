"""Offline owned-row oracles for the fixed UCI comparison schedule."""

from __future__ import annotations

from sensor_gap_baseline import project_gap
from sensor_gap_task import SensorRow, SplitAssignment, mask_gap, task_manifest

from sensor_gap_comparison.uci import _uci_schedule_v1


def test_fixed_role_schedule_has_disjoint_gaps_and_expected_horizon_shape() -> None:
    rows = _uci_schedule_v1()

    assert len(rows) == 27
    assert tuple((row[0], row[1], row[2]) for row in rows[::9]) == (
        ("train", 0, 5184),
        ("validation", 5184, 6912),
        ("test", 6912, 8640),
    )
    expected_first_starts = {"train": 36, "validation": 5220, "test": 6948}
    for role in ("train", "validation", "test"):
        role_rows = tuple(row for row in rows if row[0] == role)
        assert len(role_rows) == 9
        assert tuple(row[4] for row in role_rows[:3]) == tuple(
            expected_first_starts[role] + offset for offset in (0, 48, 108)
        )
        assert sum(row[5] == 3 for row in role_rows) == 3
        assert sum(row[5] == 12 for row in role_rows) == 3
        assert sum(row[5] == 36 for row in role_rows) == 3
        assert all(row[3] == index for index, row in enumerate(role_rows[::3]))
        assert all(row[4] - 36 >= row[1] for row in role_rows)
        assert all(row[4] + row[5] <= row[2] for row in role_rows)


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
