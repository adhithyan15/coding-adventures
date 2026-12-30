"""Prefix admission and projection using only fabricated indoor rows."""

import struct
import sys
from dataclasses import replace
from hashlib import sha256

import pytest
from sensor_gap_task import SensorRow

from sensor_gap_comparison.replay_inputs import DevelopmentPrefixIdentity

_SERIES = "uci374-indoor-v1"
_STARTS = (
    ("train", 0, 36, 3),
    ("train", 0, 84, 12),
    ("train", 0, 144, 36),
    ("train", 1, 1812, 3),
    ("train", 1, 1860, 12),
    ("train", 1, 1920, 36),
    ("train", 2, 3588, 3),
    ("train", 2, 3636, 12),
    ("train", 2, 3696, 36),
    ("validation", 0, 5220, 3),
    ("validation", 0, 5268, 12),
    ("validation", 0, 5328, 36),
    ("validation", 1, 5844, 3),
    ("validation", 1, 5892, 12),
    ("validation", 1, 5952, 36),
    ("validation", 2, 6468, 3),
    ("validation", 2, 6516, 12),
    ("validation", 2, 6576, 36),
)


@pytest.fixture(scope="module")
def owned_rows():
    return tuple(
        SensorRow(
            _SERIES,
            step,
            tuple(
                None if room == 5 else 18 + room / 8 + (step % 64) / 16
                for room in range(9)
            ),
            tuple(
                None if room == 5 else 45 + room / 4 + (step % 64) / 8
                for room in range(9)
            ),
        )
        for step in range(6912)
    )


def _pin(rows):
    # Independent streaming framing, with no production digest helper.
    hasher = sha256(b"sensor-gap-development-prefix-v1\0uci374-indoor-v1\0")
    for boundary in (0, 5184, 5184, 6912):
        hasher.update(boundary.to_bytes(4, "little"))
    for row in rows:
        hasher.update(row.step.to_bytes(4, "little"))
        for value in (*row.temperatures_c, *row.humidities_percent):
            hasher.update(
                b"\x00" if value is None else b"\x01" + struct.pack("<d", value)
            )
    return DevelopmentPrefixIdentity(hasher.hexdigest())


def _project(rows, pin):
    from sensor_gap_comparison.development_projection import (
        project_verified_development_prefix,
    )

    return project_verified_development_prefix(rows, pin)


def _update_channel(cells, index, value):
    return (*cells[:index], value, *cells[index + 1 :])


def _changed(rows, step, *, t4, rh4):
    row = rows[step]
    updated = replace(
        row,
        temperatures_c=_update_channel(row.temperatures_c, 3, t4),
        humidities_percent=_update_channel(row.humidities_percent, 3, rh4),
    )
    return (*rows[:step], updated, *rows[step + 1 :])


def test_projects_exact_development_schedule_and_independent_scalar_oracle(owned_rows):
    pin = _pin(owned_rows)
    result = _project(owned_rows, pin)
    assert result.prefix == pin
    assert (
        tuple(
            (item.role, item.block, item.start_step, item.gap_steps)
            for item in result.windows
        )
        == _STARTS
    )
    assert len(result.labels) == len(_STARTS)
    for window, labels in zip(result.windows, result.labels, strict=True):
        assert window.role == window.features.split == labels.role
        assert (window.start_step, window.anchor_step) == (
            labels.start_step,
            labels.start_step - 1,
        )
        assert len(window.features.rows) == len(labels.values_c) == window.gap_steps
        for offset, (features, target) in enumerate(
            zip(window.features.rows, labels.values_c, strict=True)
        ):
            anchor = window.anchor_step
            delta = ((window.start_step + offset) % 64 - anchor % 64) / 16
            assert features == (
                18 + 3 / 8 + (anchor % 64) / 16,
                float(offset + 1),
                delta,
                2 * delta,
                delta,
                delta,
                2 * delta,
                0.0,
            )
            assert target == 18 + 3 / 8 + ((window.start_step + offset) % 64) / 16


def test_prefix_framing_packs_in_place_and_updates_once_per_row(owned_rows):
    # A shorter frame between two full frames must not hash stale bytes.
    rows = _changed(owned_rows, 1, t4=None, rh4=None)
    pin = _pin(rows)
    allocating_packs = 0
    digest_updates = 0

    def observe(frame, event, argument):
        nonlocal allocating_packs, digest_updates
        if (
            event != "c_call"
            or frame.f_globals["__name__"]
            != "sensor_gap_comparison.development_projection"
        ):
            return
        if argument.__name__ == "pack" and isinstance(
            getattr(argument, "__self__", None), struct.Struct
        ):
            allocating_packs += 1
        elif argument.__name__ == "update":
            digest_updates += 1

    previous = sys.getprofile()
    sys.setprofile(observe)
    try:
        result = _project(rows, pin)
    finally:
        sys.setprofile(previous)

    assert result.prefix == pin
    assert len(result.windows) == len(result.labels) == len(_STARTS)
    assert (allocating_packs, digest_updates) == (0, len(rows))


def test_84_uses_step_81_only_when_immediate_context_is_missing(owned_rows):
    changed = _changed(owned_rows, 82, t4=None, rh4=None)
    changed = _changed(changed, 83, t4=None, rh4=None)
    result = _project(changed, _pin(changed))
    window = result.windows[1]
    assert (window.start_step, window.anchor_step) == (84, 81)
    assert window.features.rows[0] == (
        18 + 3 / 8 + 17 / 16,
        3.0,
        3 / 16,
        3 / 8,
        3 / 16,
        3 / 16,
        3 / 8,
        0.0,
    )
    assert result.labels[1].values_c[0] == 18 + 3 / 8 + 20 / 16


def test_masked_label_and_rh4_changes_do_not_enter_features(owned_rows):
    first = _project(owned_rows, _pin(owned_rows))
    changed = _changed(owned_rows, 84, t4=25.0, rh4=80.0)
    second = _project(changed, _pin(changed))
    assert first.prefix != second.prefix
    assert first.windows == second.windows
    assert second.labels[1].values_c == (25.0, *first.labels[1].values_c[1:])
    assert first.labels[:1] == second.labels[:1]
    assert first.labels[2:] == second.labels[2:]


def test_owned_excluded_suffix_is_rejected_before_any_row_access(owned_rows):
    class Unreadable:
        def __getattribute__(self, name):
            raise AssertionError("excluded suffix was inspected")

    pin = _pin(owned_rows)
    extended_a = (*owned_rows, Unreadable())
    extended_b = (*owned_rows, Unreadable(), Unreadable())
    for invalid in (
        extended_a,
        extended_b,
        (Unreadable(), *owned_rows),
        owned_rows[:-1],
    ):
        with pytest.raises(ValueError, match="6912"):
            _project(invalid, pin)
    assert _project(extended_a[:6912], pin) == _project(extended_b[:6912], pin)


def test_rejects_wrong_claims_and_changed_unselected_rows(owned_rows):
    pin = _pin(owned_rows)
    for bad in (
        replace(pin, validation=(5184, 8640)),
        replace(pin, sha256="F" * 64),
        object(),
    ):
        with pytest.raises(ValueError, match="prefix"):
            _project(owned_rows, bad)
    changes = _changed(owned_rows, 6911, t4=33.0, rh4=77.0)
    with pytest.raises(ValueError, match="digest"):
        _project(changes, pin)
    with pytest.raises(ValueError, match="digest"):
        _project(owned_rows, replace(pin, sha256="0" * 64))


def test_signed_zero_is_part_of_exact_binary64_identity(owned_rows):
    first = _changed(owned_rows, 0, t4=0.0, rh4=45.0)
    second = _changed(owned_rows, 0, t4=-0.0, rh4=45.0)
    pin = _pin(first)
    assert _pin(second).sha256 != pin.sha256
    with pytest.raises(ValueError, match="digest"):
        _project(second, pin)


@pytest.mark.parametrize("changed", ["label", "anchor"])
def test_in_scope_windows_require_known_labels_and_observed_anchors(
    owned_rows, changed
):
    if changed == "label":
        prefix = _changed(owned_rows, 36, t4=None, rh4=None)
    else:
        prefix = owned_rows
        for step in range(36):
            prefix = _changed(prefix, step, t4=None, rh4=None)
    pin = _pin(prefix)
    with pytest.raises(ValueError, match="digest"):
        _project(prefix, replace(pin, sha256="0" * 64))
    with pytest.raises(ValueError, match=changed):
        _project(prefix, pin)


def test_rejects_wrong_type_series_order_and_present_room_six(owned_rows):
    pin = _pin(owned_rows)
    row = owned_rows[0]
    wrong_temperature = _update_channel(row.temperatures_c, 5, 15.0)
    wrong_humidity = _update_channel(row.humidities_percent, 5, 55.0)
    for bad in (
        object(),
        object.__new__(SensorRow),
        replace(row, series_id="other"),
        replace(row, step=1),
        replace(row, temperatures_c=wrong_temperature),
        replace(row, humidities_percent=wrong_humidity),
    ):
        with pytest.raises(ValueError, match="SensorRow|series|room-six"):
            _project((bad, *owned_rows[1:]), pin)
    with pytest.raises(ValueError, match="6912"):
        _project(list(owned_rows), pin)
