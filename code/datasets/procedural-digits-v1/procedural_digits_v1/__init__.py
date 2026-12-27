"""Deterministic, original integer-stroke digits for a bounded smoke corpus.

The module is deliberately pure at its boundary: record generation returns
bytes and metadata, and leaves storage to the caller. A tiny rasterizer turns
integer polylines into RGBA pixels, then the repository PNG codec serializes
them. No font, clock, host randomness, or filesystem is involved.
"""

from __future__ import annotations

from dataclasses import dataclass
from hashlib import sha256
from itertools import pairwise

from coding_adventures_test_bootstrap.prng import SplitMix64, fnv1a64
from image_codec_png import encode_png
from pixel_container import PixelContainer

__all__ = ["DigitRecord", "generate_records", "regenerate_record"]

_WIDTH = 24
_HEIGHT = 24
_SEED = 0x23849D161B
_BACKGROUND = (255, 255, 255, 255)
_FOREGROUND = (0, 0, 0, 255)

# These are new, coarse integer polylines authored for this fixture. Each tuple
# describes an independent pen stroke, in (x, y) coordinates on a 24px canvas.
_STROKES: tuple[tuple[tuple[tuple[int, int], ...], ...], ...] = (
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


@dataclass(frozen=True, slots=True)
class DigitRecord:
    """One generated training item with reproducible source and encoded bytes."""

    item_id: str
    label: int
    variant: int
    png_bytes: bytes
    sha256: str
    source_payload: bytes


def _seed_for(label: int, variant: int) -> int:
    """Derive a stable independent nuisance stream for this item identity."""
    key = f"procedural-digits-v1/{label}/{variant}".encode("ascii")
    return _SEED ^ fnv1a64(key)


def _line_points(
    start: tuple[int, int], end: tuple[int, int]
) -> tuple[tuple[int, int], ...]:
    """Bresenham's integer walk includes both endpoints and needs no float math."""
    x, y = start
    x_end, y_end = end
    dx, dy = abs(x_end - x), abs(y_end - y)
    sx = 1 if x < x_end else -1
    sy = 1 if y < y_end else -1
    err = dx - dy
    points: list[tuple[int, int]] = []
    while True:
        points.append((x, y))
        if x == x_end and y == y_end:
            return tuple(points)
        twice = 2 * err
        if twice > -dy:
            err -= dy
            x += sx
        if twice < dx:
            err += dx
            y += sy


def _paint(container: PixelContainer, x: int, y: int, width: int) -> None:
    """Paint a small square nib, clipping at the canvas edge."""
    radius = width // 2
    for py in range(max(0, y - radius), min(_HEIGHT, y + radius + 1)):
        for px in range(max(0, x - radius), min(_WIDTH, x + radius + 1)):
            offset = (py * _WIDTH + px) * 4
            container.data[offset : offset + 4] = bytes(_FOREGROUND)


def _render(label: int, variant: int) -> tuple[bytes, bytes]:
    """Return canonical source bytes and the portable RGBA PNG for one item."""
    rng = SplitMix64(_seed_for(label, variant))
    shift_x = variant % 5 - 2
    shift_y = (variant // 5) * 2 - 1
    width = 1 + rng.bounded(3)
    container = PixelContainer(_WIDTH, _HEIGHT)
    for offset in range(0, len(container.data), 4):
        container.data[offset : offset + 4] = bytes(_BACKGROUND)
    strokes = _STROKES[label]
    for stroke in strokes:
        for start, end in pairwise(stroke):
            for x, y in _line_points(start, end):
                _paint(container, x + shift_x, y + shift_y, width)
    source = bytearray((label, variant, shift_x & 0xFF, shift_y & 0xFF, width))
    for stroke in strokes:
        source.append(len(stroke))
        for x, y in stroke:
            source.extend((x, y))
    return bytes(source), encode_png(container)


def _record(label: int, variant: int) -> DigitRecord:
    """Build one immutable record through the same path used by both APIs."""
    source, png = _render(label, variant)
    return DigitRecord(
        item_id=f"procedural-digits-v1/digit-{label}/variant-{variant}",
        label=label,
        variant=variant,
        png_bytes=png,
        sha256=sha256(png).hexdigest(),
        source_payload=source,
    )


def regenerate_record(item_id: str) -> DigitRecord:
    """Regenerate exactly one record from its canonical stable ID.

    IDs are parsed as data identifiers only. Noncanonical or out-of-range IDs
    raise ``ValueError``; this function never interprets an ID as a path.
    """
    if type(item_id) is not str:
        raise TypeError("item_id must be a built-in string")
    if len(item_id) != 38:
        raise ValueError("invalid-item-id-length")
    parts = item_id.split("/")
    if len(parts) != 3 or parts[0] != "procedural-digits-v1":
        raise ValueError("invalid-item-id")
    digit_part, variant_part = parts[1], parts[2]
    if not digit_part.startswith("digit-") or not variant_part.startswith("variant-"):
        raise ValueError("invalid-item-id")
    digit_text = digit_part.removeprefix("digit-")
    variant_text = variant_part.removeprefix("variant-")
    if not digit_text.isdecimal() or not variant_text.isdecimal():
        raise ValueError("invalid-item-id")
    label, variant = int(digit_text), int(variant_text)
    if digit_text != str(label) or variant_text != str(variant):
        raise ValueError("invalid-item-id")
    if not 0 <= label < 10 or not 0 <= variant < 10:
        raise ValueError("invalid-item-id")
    return _record(label, variant)


def generate_records() -> tuple[DigitRecord, ...]:
    """Generate all 100 stable TRAIN/smoke records in label-major order."""
    return tuple(
        _record(label, variant) for label in range(10) for variant in range(10)
    )
