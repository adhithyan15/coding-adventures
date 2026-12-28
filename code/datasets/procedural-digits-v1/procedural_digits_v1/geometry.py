"""Authored integer centerlines for registered TRAIN geometry families.

Each family has ten complete, independently drawn digit designs. These source
centerlines are not derived from the smoke glyphs by affine transforms; the
families use different path topology and point placement. The return API is
immutable and has no image, filesystem, or process authority.
"""

from __future__ import annotations

from hashlib import sha256

from procedural_digits_v1.registry import AUTHORED_GEOMETRY_FAMILY_IDS

Point = tuple[int, int]
Stroke = tuple[Point, ...]
Design = tuple[Stroke, ...]
Family = tuple[Design, ...]

__all__ = ["family_centerlines", "geometry_fingerprint"]

# Family 00 is the original closed/angled and mixed-stroke source table from
# the 100-record smoke fixture. It is bound here without changing that fixture.
_FAMILY_00: Family = (
    (((7, 5), (15, 5), (16, 8), (16, 16), (15, 19), (7, 19), (6, 16), (6, 8), (7, 5)),),
    (((9, 9), (12, 5), (14, 5), (14, 19)), ((9, 19), (17, 19))),
    (
        (
            (6, 8),
            (8, 5),
            (15, 5),
            (17, 8),
            (16, 10),
            (7, 14),
            (6, 17),
            (8, 19),
            (16, 19),
        ),
    ),
    (
        ((6, 6), (15, 5), (17, 8), (15, 11), (10, 12)),
        ((10, 12), (15, 12), (17, 15), (16, 18), (13, 19), (6, 18)),
    ),
    (((14, 19), (14, 5), (6, 14), (18, 14)),),
    (
        (
            (17, 5),
            (7, 5),
            (6, 11),
            (13, 10),
            (16, 12),
            (17, 16),
            (15, 19),
            (8, 19),
            (6, 17),
        ),
    ),
    (
        (
            (16, 6),
            (13, 5),
            (8, 7),
            (6, 12),
            (6, 16),
            (9, 19),
            (15, 18),
            (17, 15),
            (16, 12),
            (12, 11),
            (7, 13),
        ),
    ),
    (((6, 5), (18, 5), (11, 19)),),
    (
        (
            (11, 12),
            (7, 11),
            (6, 8),
            (8, 5),
            (15, 5),
            (17, 8),
            (16, 11),
            (11, 12),
            (7, 13),
            (6, 16),
            (8, 19),
            (15, 19),
            (17, 16),
            (16, 13),
            (11, 12),
        ),
    ),
    (
        (
            (16, 12),
            (12, 13),
            (8, 12),
            (6, 9),
            (7, 6),
            (10, 5),
            (15, 6),
            (17, 10),
            (17, 15),
            (14, 19),
            (9, 19),
            (7, 17),
        ),
    ),
)

# Family 01 uses open, angular outlines and separate pen lifts. These point
# sequences were authored directly for this family and share no transformed
# coordinate scaffold with family 00.
_FAMILY_01: Family = (
    (
        (
            (4, 10),
            (6, 6),
            (11, 4),
            (16, 5),
            (19, 9),
            (19, 14),
            (16, 18),
            (11, 20),
            (6, 18),
            (4, 14),
            (4, 10),
        ),
    ),
    (((7, 8), (11, 4), (14, 5), (14, 18)), ((8, 20), (18, 20))),
    (
        (
            (5, 8),
            (8, 4),
            (15, 4),
            (19, 7),
            (18, 10),
            (7, 15),
            (5, 18),
            (8, 20),
            (19, 19),
        ),
    ),
    (
        ((5, 6), (12, 4), (17, 6), (18, 9), (15, 12), (10, 12)),
        ((10, 12), (16, 13), (19, 16), (16, 19), (8, 20), (5, 18)),
    ),
    (((16, 20), (16, 4), (5, 14), (20, 14)),),
    (
        (
            (18, 4),
            (7, 4),
            (5, 10),
            (13, 9),
            (18, 12),
            (18, 16),
            (14, 20),
            (7, 19),
            (5, 17),
        ),
    ),
    (
        (
            (18, 5),
            (13, 4),
            (8, 7),
            (5, 12),
            (5, 16),
            (9, 20),
            (15, 19),
            (19, 15),
            (17, 12),
            (12, 11),
            (7, 14),
        ),
    ),
    (((4, 6), (19, 5), (10, 20)),),
    (
        ((12, 11), (7, 10), (5, 7), (8, 4), (15, 4), (19, 7), (18, 10), (12, 11)),
        ((12, 11), (7, 13), (5, 17), (9, 20), (16, 20), (19, 17), (17, 13), (12, 11)),
    ),
    (
        (
            (18, 11),
            (14, 13),
            (8, 12),
            (5, 9),
            (7, 5),
            (13, 4),
            (18, 8),
            (19, 13),
            (17, 17),
            (13, 20),
            (8, 19),
            (5, 16),
        ),
    ),
)

# Family 02 uses loop pairs, hooks, and long return strokes. All coordinates
# below are a separate hand-authored centerline set rather than an affine
# variation of either preceding family.
_FAMILY_02: Family = (
    (
        (
            (12, 3),
            (17, 4),
            (20, 8),
            (19, 11),
            (15, 12),
            (9, 12),
            (5, 10),
            (4, 7),
            (7, 4),
            (12, 3),
        ),
        ((9, 12), (5, 15), (5, 18), (10, 20), (16, 20), (20, 17), (19, 14), (15, 12)),
    ),
    (((8, 7), (11, 4), (14, 4), (15, 8), (15, 19)), ((8, 20), (19, 20))),
    (
        (
            (5, 7),
            (8, 4),
            (15, 4),
            (19, 7),
            (18, 10),
            (6, 16),
            (5, 19),
            (9, 20),
            (19, 19),
        ),
    ),
    (
        ((5, 5), (12, 4), (17, 6), (18, 9), (15, 12), (10, 12)),
        ((10, 12), (16, 13), (19, 16), (17, 19), (10, 20), (5, 18)),
    ),
    (((15, 20), (15, 4), (5, 13), (20, 13)),),
    (
        (
            (19, 4),
            (7, 4),
            (5, 9),
            (6, 12),
            (13, 11),
            (18, 13),
            (19, 16),
            (16, 20),
            (9, 20),
            (5, 17),
        ),
    ),
    (
        (
            (17, 4),
            (11, 4),
            (6, 8),
            (4, 14),
            (6, 18),
            (11, 20),
            (17, 18),
            (20, 14),
            (18, 11),
            (12, 11),
            (6, 14),
        ),
    ),
    (((5, 5), (20, 4), (12, 11), (8, 20)),),
    (
        (
            (11, 12),
            (6, 11),
            (4, 8),
            (6, 5),
            (12, 4),
            (18, 6),
            (19, 9),
            (17, 11),
            (11, 12),
        ),
        ((11, 12), (6, 14), (4, 17), (7, 20), (14, 20), (19, 17), (17, 14), (11, 12)),
    ),
    (
        (
            (18, 13),
            (13, 12),
            (7, 13),
            (4, 10),
            (6, 6),
            (11, 4),
            (17, 6),
            (20, 10),
            (20, 15),
            (16, 19),
            (10, 20),
            (5, 17),
        ),
    ),
)


# Families 03 and 04 are independent centerline drawings with broader loops,
# angular diagonals, and alternate stroke breaks authored specifically here.
_FAMILY_03: Family = (
    (
        (
            (5, 4),
            (10, 3),
            (17, 5),
            (19, 10),
            (17, 16),
            (11, 20),
            (6, 17),
            (4, 11),
            (5, 4),
        ),
    ),
    (((8, 7), (12, 3), (15, 6), (15, 18)), ((7, 20), (19, 19))),
    (((4, 6), (9, 3), (17, 4), (19, 8), (6, 15), (4, 18), (8, 20), (19, 18)),),
    (
        ((5, 4), (14, 3), (19, 7), (16, 11), (9, 12)),
        ((9, 12), (16, 13), (19, 17), (15, 20), (6, 19)),
    ),
    (((15, 20), (15, 3), (4, 14), (20, 14)),),
    (((19, 3), (6, 4), (5, 10), (14, 9), (19, 13), (17, 18), (11, 20), (5, 17)),),
    (
        (
            (17, 3),
            (11, 4),
            (5, 9),
            (4, 15),
            (9, 20),
            (16, 18),
            (19, 13),
            (15, 10),
            (8, 13),
        ),
    ),
    (((4, 4), (20, 3), (9, 20)),),
    (
        ((11, 11), (5, 10), (4, 6), (9, 3), (17, 4), (20, 8), (17, 11), (11, 11)),
        ((11, 11), (5, 14), (4, 18), (10, 20), (18, 18), (20, 14), (11, 11)),
    ),
    (
        (
            (18, 12),
            (12, 13),
            (6, 11),
            (4, 7),
            (8, 3),
            (16, 5),
            (20, 10),
            (19, 16),
            (14, 20),
            (7, 19),
        ),
    ),
)

_FAMILY_04: Family = (
    (
        (
            (12, 2),
            (17, 4),
            (20, 9),
            (17, 13),
            (12, 14),
            (6, 12),
            (4, 7),
            (8, 3),
            (12, 2),
        ),
        ((12, 14), (17, 16), (18, 20), (11, 21), (5, 18), (6, 14)),
    ),
    (((6, 8), (10, 4), (13, 7), (14, 18)), ((8, 21), (19, 19))),
    (((5, 5), (11, 3), (17, 6), (18, 10), (7, 15), (5, 19), (12, 20), (19, 17)),),
    (
        ((5, 6), (11, 3), (17, 5), (18, 9), (13, 12), (8, 12)),
        ((8, 12), (15, 13), (19, 16), (16, 20), (9, 20), (5, 17)),
    ),
    (((16, 21), (16, 3), (5, 13), (21, 13)),),
    (((18, 3), (7, 3), (5, 8), (12, 9), (18, 12), (19, 17), (13, 20), (6, 18)),),
    (
        (
            (18, 4),
            (12, 3),
            (6, 7),
            (4, 13),
            (7, 19),
            (13, 21),
            (18, 17),
            (20, 13),
            (15, 10),
            (8, 13),
        ),
    ),
    (((5, 3), (19, 4), (7, 21)),),
    (
        ((12, 10), (7, 9), (4, 5), (10, 3), (17, 5), (20, 9), (17, 12), (12, 10)),
        ((12, 10), (7, 14), (4, 18), (11, 21), (18, 19), (20, 15), (12, 10)),
    ),
    (
        (
            (17, 12),
            (12, 14),
            (7, 12),
            (4, 8),
            (7, 4),
            (14, 3),
            (19, 8),
            (20, 14),
            (17, 19),
            (10, 21),
            (5, 17),
        ),
    ),
)

_FAMILY_05: Family = (
    (
        (
            (3, 12),
            (5, 6),
            (11, 3),
            (17, 5),
            (20, 10),
            (18, 16),
            (12, 20),
            (6, 18),
            (3, 12),
        ),
    ),
    (((6, 8), (10, 3), (14, 6), (13, 18)), ((7, 20), (19, 18))),
    (((4, 5), (10, 3), (17, 5), (19, 9), (8, 15), (4, 19), (12, 20), (20, 17)),),
    (
        ((4, 6), (10, 3), (17, 5), (19, 9), (14, 12), (8, 11)),
        ((8, 11), (15, 14), (19, 17), (14, 20), (7, 19)),
    ),
    (((17, 20), (17, 3), (4, 15), (21, 15)),),
    (((20, 4), (7, 3), (4, 9), (14, 10), (19, 13), (18, 18), (11, 20), (5, 17)),),
    (
        (
            (18, 4),
            (12, 3),
            (6, 7),
            (3, 13),
            (7, 19),
            (14, 20),
            (19, 15),
            (16, 11),
            (8, 14),
        ),
    ),
    (((3, 5), (20, 3), (8, 21)),),
    (
        ((12, 11), (6, 10), (3, 6), (9, 3), (17, 5), (20, 9), (16, 12), (12, 11)),
        ((12, 11), (6, 14), (4, 18), (11, 21), (18, 19), (20, 15), (12, 11)),
    ),
    (
        (
            (19, 12),
            (13, 14),
            (7, 12),
            (4, 8),
            (8, 3),
            (16, 4),
            (20, 9),
            (19, 16),
            (14, 20),
            (7, 19),
        ),
    ),
)

_FAMILIES: dict[str, Family] = {
    AUTHORED_GEOMETRY_FAMILY_IDS[0]: _FAMILY_00,
    AUTHORED_GEOMETRY_FAMILY_IDS[1]: _FAMILY_01,
    AUTHORED_GEOMETRY_FAMILY_IDS[2]: _FAMILY_02,
    "geometry-family-03": _FAMILY_03,
    "geometry-family-04": _FAMILY_04,
    "geometry-family-05": _FAMILY_05,
}


def family_centerlines(family_id: str, label: int) -> Design:
    """Read one immutable digit design from an authored TRAIN family."""
    if type(family_id) is not str or type(label) is not int:
        raise TypeError("family_id must be a built-in string and label an integer")
    if len(family_id) != 18:
        raise ValueError("invalid-family-id-length")
    if family_id not in _FAMILIES or not 0 <= label < 10:
        raise ValueError("unknown-geometry-coordinate")
    return _FAMILIES[family_id][label]


def geometry_fingerprint(family_id: str) -> str:
    """Hash a family's ten designs in label/stroke/point order."""
    if type(family_id) is not str:
        raise TypeError("family_id must be a built-in string")
    if len(family_id) != 18:
        raise ValueError("invalid-family-id-length")
    if family_id not in _FAMILIES:
        raise ValueError("unknown-geometry-coordinate")
    payload = bytearray()
    for label, design in enumerate(_FAMILIES[family_id]):
        payload.extend((label, len(design)))
        for stroke in design:
            payload.append(len(stroke))
            for x, y in stroke:
                payload.extend((x, y))
    return sha256(payload).hexdigest()
