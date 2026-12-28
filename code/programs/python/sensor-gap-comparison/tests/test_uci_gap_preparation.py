"""Owned synthetic controls for bounded development gap preparation."""

from __future__ import annotations

import pytest
from sensor_gap_baseline import ProjectedGap
from sensor_gap_task import SensorRow

from sensor_gap_comparison import prepare_uci374_development_gap_v1


class _Projector:
    def __init__(self):
        self.calls = []

    def project_gap(self, example, *, series_id, gap_start_step, assignment, anchor):
        self.calls.append((example, series_id, gap_start_step, assignment, anchor))
        return ProjectedGap(
            assignment.group,
            ((20.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0),) * example.gap_steps,
        )


def _rows(count=51, series_id="owned-synthetic-series-01"):
    return tuple(
        SensorRow(series_id, step, (20.0,) * 9, (40.0,) * 9) for step in range(count)
    )


def test_preparation_reuses_existing_gap_mask_projection_and_baselines():
    rows = _rows()
    projector = _Projector()
    gap = prepare_uci374_development_gap_v1(
        role="validation",
        block=2,
        start=48,
        length=3,
        rows=rows,
        source_id="owned-synthetic-source-01",
        projector=projector,
    )

    assert gap.role == "validation"
    assert gap.block == 2
    assert gap.series_id == rows[0].series_id
    assert gap.source_id == "owned-synthetic-source-01"
    assert gap.assignment.group == "validation"
    assert gap.assignment.first_step == 0
    assert gap.assignment.stop_step == 51
    assert gap.assignment.valid_gap_start_min == 36
    assert gap.assignment.valid_gap_start_max == 48
    assert gap.start == 48 and gap.length == 3
    assert gap.labels == (20.0, 20.0, 20.0)
    assert gap.example.targets == (None, None, None)
    assert gap.example.label_available == (False, False, False)
    assert gap.projected.split == "validation"
    assert len(projector.calls) == 1


def test_role_is_rejected_before_rows_or_projector_are_inspected():
    with pytest.raises(ValueError, match="role"):
        prepare_uci374_development_gap_v1(
            role="test",
            block=object(),
            start=object(),
            length=object(),
            rows=object(),
            source_id=object(),
            projector=object(),
        )


def test_extra_tail_is_rejected_before_projection():
    projector = _Projector()
    with pytest.raises(ValueError, match="exactly start plus length"):
        prepare_uci374_development_gap_v1(
            role="train",
            block=0,
            start=48,
            length=3,
            rows=_rows(52),
            source_id="owned-synthetic-source-01",
            projector=projector,
        )
    assert projector.calls == []


def test_fixed_bounds_owned_rows_and_projector_protocol_are_checked_early():
    rows = _rows()
    mixed_series = list(rows)
    mixed_series[10] = SensorRow(
        "owned-synthetic-other-series",
        10,
        (20.0,) * 9,
        (40.0,) * 9,
    )
    wrong_step = list(rows)
    wrong_step[10] = SensorRow(
        rows[10].series_id,
        11,
        rows[10].temperatures_c,
        rows[10].humidities_percent,
    )
    wrong_type = (*rows[:10], object(), *rows[11:])
    cases = (
        ({"block": True}, "block"),
        ({"block": 3}, "block"),
        ({"length": True}, "length"),
        ({"length": 6}, "length"),
        ({"start": True}, "start"),
        ({"start": 35}, "start"),
        ({"start": 9998}, "start"),
        ({"rows": list(rows)}, "exactly start plus length"),
        ({"rows": tuple(mixed_series)}, "one contiguous"),
        ({"rows": tuple(wrong_step)}, "one contiguous"),
        ({"rows": wrong_type}, "SensorRow"),
        ({"rows": _rows(series_id="unowned-series")}, "identities"),
        ({"source_id": "unowned-source"}, "identities"),
    )
    for changes, message in cases:
        projector = _Projector()
        arguments = {
            "role": "train",
            "block": 0,
            "start": 48,
            "length": 3,
            "rows": rows,
            "source_id": "owned-synthetic-source-01",
            "projector": projector,
        }
        arguments.update(changes)
        with pytest.raises((TypeError, ValueError), match=message):
            prepare_uci374_development_gap_v1(**arguments)
        assert projector.calls == []

    arguments["rows"] = rows
    arguments["source_id"] = "owned-synthetic-source-01"
    arguments["projector"] = object()
    with pytest.raises(TypeError, match="project_gap"):
        prepare_uci374_development_gap_v1(**arguments)
