"""Public readback and independent uniqueness checks for authored geometry."""

from procedural_digits_v1.geometry import family_centerlines, geometry_fingerprint
from procedural_digits_v1.registry import AUTHORED_GEOMETRY_FAMILY_IDS


def _independent_signature(strokes: object) -> tuple[object, ...]:
    """Canonical test-side tuple oracle, independent of production hashing."""
    return tuple(tuple(tuple(point) for point in stroke) for stroke in strokes)  # type: ignore[union-attr]


def test_three_train_families_read_back_ten_complete_digit_designs() -> None:
    assert AUTHORED_GEOMETRY_FAMILY_IDS == (
        "geometry-family-00",
        "geometry-family-01",
        "geometry-family-02",
    )
    for family_id in AUTHORED_GEOMETRY_FAMILY_IDS:
        assert len({family_centerlines(family_id, digit) for digit in range(10)}) == 10
        assert len(geometry_fingerprint(family_id)) == 64


def test_authored_families_are_distinct_under_independent_geometry_oracle() -> None:
    signatures = {
        (family_id, digit): _independent_signature(family_centerlines(family_id, digit))
        for family_id in AUTHORED_GEOMETRY_FAMILY_IDS
        for digit in range(10)
    }
    assert len(set(signatures.values())) == 30
    assert signatures[("geometry-family-00", 0)][0][0] == (7, 5)
    assert signatures[("geometry-family-01", 0)][0][0] == (4, 10)
    assert signatures[("geometry-family-02", 0)][0][0] == (12, 3)
    assert len(signatures[("geometry-family-00", 0)][0]) == 9
    assert len(signatures[("geometry-family-01", 0)][0]) == 11
    assert len(signatures[("geometry-family-02", 0)]) == 2
    fingerprints = {
        geometry_fingerprint(family_id) for family_id in AUTHORED_GEOMETRY_FAMILY_IDS
    }
    assert len(fingerprints) == 3
    assert geometry_fingerprint("geometry-family-00") == (
        "0f444b48dc2b154e0abe3d251da90f8976bbe211e9abb373e2405fb3c166879e"
    )


def test_geometry_lookup_rejects_unknown_family_and_label() -> None:
    for family_id, digit in (("geometry-family-03", 0), ("geometry-family-00", 10)):
        try:
            family_centerlines(family_id, digit)
        except ValueError as error:
            assert str(error) == "unknown-geometry-coordinate"
        else:
            raise AssertionError("accepted an unregistered geometry coordinate")


def test_geometry_apis_reject_wrong_length_before_lookup() -> None:
    for lookup in (family_centerlines, geometry_fingerprint):
        try:
            lookup(
                "geometry-family-00x", 0
            ) if lookup is family_centerlines else lookup("geometry-family-00x")
        except ValueError as error:
            assert str(error) == "invalid-family-id-length"
        else:
            raise AssertionError("accepted an overlength family ID")


def test_upright_shard_and_regeneration_are_deterministic_and_bounded() -> None:
    from procedural_digits_v1.shards import iter_style_shard, regenerate_shard_record

    records = tuple(iter_style_shard("geometry-family-00", "upright"))
    assert len(records) == 100
    assert [(row.label, row.variant) for row in records] == [
        (label, variant) for label in range(10) for variant in range(10)
    ]
    assert all(row.split == "train" and row.style_id == "upright" for row in records)
    assert all(len(row.png_bytes) <= 4096 for row in records)
    assert all(regenerate_shard_record(row.item_id) == row for row in records)
    assert tuple(iter_style_shard("geometry-family-00", "upright")) == records


def test_shard_identifier_lengths_are_rejected_before_parsing() -> None:
    from procedural_digits_v1.shards import iter_style_shard, regenerate_shard_record

    for action in (
        lambda: tuple(iter_style_shard("geometry-family-00", "short")),
        lambda: tuple(iter_style_shard("geometry-family-00", "uprighx")),
        lambda: regenerate_shard_record("x" * 66),
    ):
        try:
            action()
        except ValueError as error:
            assert str(error) in {
                "invalid-style-id-length",
                "invalid-shard-item-id-length",
                "unsupported-train-style-shard",
            }
        else:
            raise AssertionError("accepted an overlength shard identifier")
