"""Authored integer centerlines for the first three TRAIN geometry families.

Each family has ten complete, independently drawn digit designs. These source
centerlines are not derived from the smoke glyphs by affine transforms; the
three families use different path topology and point placement. The return API
is immutable and has no image, filesystem, or process authority.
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

_FAMILIES: dict[str, Family] = {
    AUTHORED_GEOMETRY_FAMILY_IDS[0]: _FAMILY_00,
    AUTHORED_GEOMETRY_FAMILY_IDS[1]: _FAMILY_01,
    AUTHORED_GEOMETRY_FAMILY_IDS[2]: _FAMILY_02,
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
