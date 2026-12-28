"""Exercise the explicit production development API and the split boundary."""

import pytest
from procedural_digits_v1 import shards
from procedural_digits_v1.geometry import family_centerlines, geometry_fingerprint
from procedural_digits_v1.registry import STYLE_SLOTS, family_split

_FAMILY = "geometry-family-14"


def _item_id(family: str, style: str = "upright") -> str:
    return f"procedural-digits-v1/{family}/{style}/digit-0/variant-0"


def test_development_style_shard_regenerates_canonical_rows() -> None:
    for style in STYLE_SLOTS:
        row = next(shards.iter_development_style_shard(_FAMILY, style))
        assert (row.family_id, row.style_id, row.split) == (
            _FAMILY,
            style,
            "development",
        )
        assert row.item_id == _item_id(_FAMILY, style)
        assert row.source_payload.startswith(row.item_id.encode("ascii") + b"\x00")
        assert 0 < len(row.png_bytes) <= 4096
        assert shards.regenerate_development_shard_record(row.item_id) == row


def test_development_family_14_has_original_centerlines() -> None:
    from procedural_digits_v1.registry import AUTHORED_DEVELOPMENT_GEOMETRY_FAMILY_IDS

    assert AUTHORED_DEVELOPMENT_GEOMETRY_FAMILY_IDS[0] == _FAMILY
    assert family_split(_FAMILY) == "development"
    designs = tuple(family_centerlines(_FAMILY, label) for label in range(10))
    assert len(set(designs)) == 10
    assert len(geometry_fingerprint(_FAMILY)) == 64
    assert all(
        len(stroke) >= 2 and all(0 <= x < 24 and 0 <= y < 24 for x, y in stroke)
        for design in designs
        for stroke in design
    )
    assert designs[0][0][0] == designs[0][0][-1] == (14, 19)
    assert designs[4][1] == ((8, 13), (12, 12), (18, 11))
    assert len(designs[9]) == 2


def test_shard_entry_points_reject_other_roles_before_rendering() -> None:
    # The test-family IDs are boundary inputs only, with no geometry or PNGs.
    for family in (
        _FAMILY,
        "geometry-family-17",
        "geometry-family-18",
        "geometry-family-19",
    ):
        with pytest.raises(ValueError, match="^unsupported-train-style-shard$"):
            next(shards.iter_style_shard(family, "upright"))
        with pytest.raises(ValueError, match="^unsupported-train-style-shard$"):
            shards.regenerate_shard_record(_item_id(family))
    for family in (
        "geometry-family-00",
        "geometry-family-17",
        "geometry-family-18",
        "geometry-family-19",
    ):
        with pytest.raises(ValueError, match="^unsupported-development-style-shard$"):
            next(shards.iter_development_style_shard(family, "upright"))
        with pytest.raises(ValueError, match="^unsupported-development-style-shard$"):
            shards.regenerate_development_shard_record(_item_id(family))


def test_development_guard_rejects_unknown_and_noncanonical_coordinates() -> None:
    unknown = "geometry-family-99"
    with pytest.raises(ValueError, match="^unknown-family-id$"):
        next(shards.iter_development_style_shard(unknown, "upright"))
    with pytest.raises(ValueError, match="^unknown-family-id$"):
        shards.regenerate_development_shard_record(_item_id(unknown))
    with pytest.raises(ValueError, match="^unsupported-development-style-shard$"):
        next(shards.iter_development_style_shard(_FAMILY, "uprighx"))
    with pytest.raises(ValueError, match="^invalid-shard-item-id-length$"):
        shards.regenerate_development_shard_record(_item_id(_FAMILY) + "1")
    with pytest.raises(ValueError, match="^invalid-shard-item-id$"):
        shards.regenerate_development_shard_record(
            _item_id(_FAMILY).replace("digit-0", "digit-０")
        )


def test_development_family_15_is_registered_and_has_original_geometry() -> None:
    from procedural_digits_v1.registry import AUTHORED_DEVELOPMENT_GEOMETRY_FAMILY_IDS

    family = "geometry-family-15"
    assert AUTHORED_DEVELOPMENT_GEOMETRY_FAMILY_IDS[:2] == (_FAMILY, family)
    assert family_split(family) == "development"
    designs = tuple(family_centerlines(family, label) for label in range(10))
    assert len(set(designs)) == 10
    assert all(
        len(stroke) >= 2 and all(0 <= x < 24 and 0 <= y < 24 for x, y in stroke)
        for design in designs
        for stroke in design
    )
    assert designs[0][0][0] == designs[0][0][-1] == (6, 10)
    assert designs[7][1] == ((9, 13), (12, 11), (16, 10))
    row = next(shards.iter_development_style_shard(family, "upright"))
    assert (row.item_id, row.split) == (_item_id(family), "development")
    assert shards.regenerate_development_shard_record(row.item_id) == row


def test_development_family_16_is_registered_and_has_original_geometry() -> None:
    from procedural_digits_v1.registry import AUTHORED_DEVELOPMENT_GEOMETRY_FAMILY_IDS

    family = "geometry-family-16"
    assert AUTHORED_DEVELOPMENT_GEOMETRY_FAMILY_IDS == (
        _FAMILY,
        "geometry-family-15",
        family,
    )
    assert family_split(family) == "development"
    designs = tuple(family_centerlines(family, label) for label in range(10))
    assert len(set(designs)) == 10
    assert all(
        len(stroke) >= 2 and all(0 <= x < 24 and 0 <= y < 24 for x, y in stroke)
        for design in designs
        for stroke in design
    )
    assert designs[0][0][0] == designs[0][0][-1] == (9, 20)
    assert len(designs[5]) == 2
    assert len(designs[7]) == 1
    row = next(shards.iter_development_style_shard(family, "wide"))
    assert (row.item_id, row.split) == (_item_id(family, "wide"), "development")
    assert shards.regenerate_development_shard_record(row.item_id) == row
