"""Owned synthetic controls for bounded development gap preparation."""

from __future__ import annotations

import pytest
from sensor_gap_baseline import ProjectedGap
from sensor_gap_comparison import prepare_uci374_development_gap_v1
from sensor_gap_task import SensorRow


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
        SensorRow(series_id, step, (20.0,) * 9, (40.0,) * 9)
        for step in range(count)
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
