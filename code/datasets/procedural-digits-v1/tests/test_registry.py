"""Family allocation invariants for the staged corpus registry."""

from collections import Counter

from procedural_digits_v1.registry import (
    FAMILY_REGISTRY,
    STYLE_SLOTS,
    family_split,
    split_record_counts,
)


def test_registry_has_twenty_whole_families_and_five_styles() -> None:
    assert len(FAMILY_REGISTRY) == 20
    assert len({family.family_id for family in FAMILY_REGISTRY}) == 20
    assert len(STYLE_SLOTS) == 5
    assert len(set(STYLE_SLOTS)) == 5
    assert Counter(family.split for family in FAMILY_REGISTRY) == {
        "train": 14,
        "development": 3,
        "test": 3,
    }


def test_split_is_attached_to_family_before_derivatives() -> None:
    for family in FAMILY_REGISTRY:
        assert family_split(family.family_id) == family.split
    assert split_record_counts() == {"train": 7000, "development": 1500, "test": 1500}


def test_registry_rejects_unknown_family_ids() -> None:
    try:
        family_split("geometry-family-20")
    except ValueError as error:
        assert str(error) == "unknown-family-id"
    else:
        raise AssertionError("accepted an unregistered family")


def test_family_split_rejects_wrong_length_before_registry_scan() -> None:
    valid_id = "geometry-family-00"
    assert len(valid_id) == 18
    try:
        family_split(valid_id + "x")
    except ValueError as error:
        assert str(error) == "invalid-family-id-length"
    else:
        raise AssertionError("accepted an overlength family ID")
