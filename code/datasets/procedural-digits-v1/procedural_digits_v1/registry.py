"""Stable family and style allocation for future corpus expansion.

This registry freezes split ownership before any family is expanded into
images. It describes allocation slots, not a qualification claim: the
hand-authored digit geometry for these additional families and style renderers
remain a later corpus step. The original 100-row smoke generator is untouched.
"""

from __future__ import annotations

from dataclasses import dataclass

__all__ = [
    "FAMILY_REGISTRY",
    "STYLE_SLOTS",
    "FamilySpec",
    "family_split",
    "split_record_counts",
]

_LABEL_COUNT = 10
_VARIANT_COUNT = 10


@dataclass(frozen=True, slots=True)
class FamilySpec:
    """One stable geometry-family identity and its whole-family partition."""

    family_id: str
    split: str


# Split positions are stable and assigned before derivative records exist.
# Authored TRAIN and development IDs bind to integer centerline tables.
# Other registered IDs remain reserved until authored.
FAMILY_REGISTRY: tuple[FamilySpec, ...] = tuple(
    FamilySpec(
        family_id=f"geometry-family-{index:02}",
        split="train" if index < 14 else "development" if index < 17 else "test",
    )
    for index in range(20)
)

# Stable procedural groups reserved within every geometry family.
STYLE_SLOTS: tuple[str, ...] = (
    "upright",
    "forward-slant",
    "backward-slant",
    "narrow",
    "wide",
)


def family_split(family_id: str) -> str:
    """Return the preassigned split for a registered family identity."""
    if type(family_id) is not str:
        raise TypeError("family_id must be a built-in string")
    if len(family_id) != 18:
        raise ValueError("invalid-family-id-length")
    for family in FAMILY_REGISTRY:
        if family.family_id == family_id:
            return family.split
    raise ValueError("unknown-family-id")


def split_record_counts() -> dict[str, int]:
    """Return target records per split for 10 labels × 10 variants per style."""
    records_per_family = len(STYLE_SLOTS) * _LABEL_COUNT * _VARIANT_COUNT
    counts = {"train": 0, "development": 0, "test": 0}
    for family in FAMILY_REGISTRY:
        counts[family.split] += records_per_family
    return counts


AUTHORED_GEOMETRY_FAMILY_IDS: tuple[str, ...] = (
    "geometry-family-00",
    "geometry-family-01",
    "geometry-family-02",
    "geometry-family-03",
    "geometry-family-04",
    "geometry-family-05",
    "geometry-family-06",
    "geometry-family-07",
    "geometry-family-08",
    "geometry-family-09",
    "geometry-family-10",
    "geometry-family-11",
    "geometry-family-12",
    "geometry-family-13",
)


AUTHORED_DEVELOPMENT_GEOMETRY_FAMILY_IDS: tuple[str, ...] = (
    "geometry-family-14",
    "geometry-family-15",
    "geometry-family-16",
)
