"""Lazy deterministic rendering for separately gated TRAIN and development shards."""

from __future__ import annotations

from collections.abc import Iterator
from dataclasses import dataclass
from hashlib import sha256
from itertools import pairwise

from coding_adventures_test_bootstrap.prng import SplitMix64, fnv1a64
from image_codec_png import encode_png
from image_geometric_transforms import Interpolation, OutOfBounds, affine, pad
from pixel_container import PixelContainer

from procedural_digits_v1 import (
    _BACKGROUND,
    _HEIGHT,
    _WIDTH,
    _line_points,
    _paint,
)
from procedural_digits_v1.geometry import family_centerlines
from procedural_digits_v1.registry import STYLE_SLOTS, family_split

__all__ = [
    "ShardRecord",
    "iter_development_style_shard",
    "iter_style_shard",
    "regenerate_development_shard_record",
    "regenerate_shard_record",
]

_STYLE_ID = "upright"
_SLANT_ID = "forward-slant"
_BACKWARD_SLANT_ID = "backward-slant"
_NARROW_ID = "narrow"
_WIDE_ID = "wide"
_VARIANT_COUNT = 10


@dataclass(frozen=True, slots=True)
class ShardRecord:
    """One bounded rendering tied to a family, style, label, and variant."""

    item_id: str
    family_id: str
    style_id: str
    split: str
    label: int
    variant: int
    source_payload: bytes
    png_bytes: bytes
    sha256: str


def _record(
    family_id: str, label: int, variant: int, style_id: str, *, split: str
) -> ShardRecord:
    strokes = family_centerlines(family_id, label)
    item_id = (
        f"procedural-digits-v1/{family_id}/{style_id}/digit-{label}/variant-{variant}"
    )
    seed_id = (
        f"procedural-digits-v1/{family_id}/{_STYLE_ID}/digit-{label}/variant-{variant}"
    )
    seed = 0x23849D161B ^ fnv1a64(seed_id.encode("ascii"))
    rng = SplitMix64(seed)
    shift_x = variant % 5 - 2
    shift_y = (variant // 5) * 2 - 1
    width = 1 + rng.bounded(3)
    image = PixelContainer(_WIDTH, _HEIGHT)
    for offset in range(0, len(image.data), 4):
        image.data[offset : offset + 4] = bytes(_BACKGROUND)
    for stroke in strokes:
        for start, end in pairwise(stroke):
            for x, y in _line_points(start, end):
                _paint(image, x + shift_x, y + shift_y, width)
    source = bytearray(item_id.encode("ascii"))
    if style_id == _SLANT_ID:
        source.extend(b"\x00SLANT1")
    elif style_id == _BACKWARD_SLANT_ID:
        source.extend(b"\x00SLANT-1")
    elif style_id == _NARROW_ID:
        source.extend(b"\x00NARROW")
    elif style_id == _WIDE_ID:
        source.extend(b"\x00WIDE")
    source.extend(
        (0, label, variant, shift_x & 0xFF, shift_y & 0xFF, width, len(strokes))
    )
    for stroke in strokes:
        source.append(len(stroke))
        for x, y in stroke:
            source.extend((x, y))
    if style_id == _WIDE_ID:
        ink_columns = [
            offset % _WIDTH
            for offset, red in enumerate(image.data[::4])
            if red != _BACKGROUND[0]
        ]
        if not ink_columns:
            raise ValueError("wide-style-empty-ink")
        left = min(ink_columns)
        ink_width = max(ink_columns) - left + 1
        phase = 2 * (left % 5) - 5
        output_width = (12 * ink_width - phase + 3) // 10
        if not ink_width < output_width <= _WIDTH:
            raise ValueError("wide-style-cannot-fit")
        offset = (output_width - ink_width) // 2
        start = min(max(0, left - offset), _WIDTH - output_width)
        source.extend((6, 5, left, start, output_width, phase & 0xFF))
        padded = pad(image, 0, 3, 0, 3, fill=_BACKGROUND)
        inverse_tx = left + 3 - (5 * start) / 6 + phase / 12
        image = affine(
            padded,
            [[5 / 6, 0.0, inverse_tx], [0.0, 1.0, 0.0]],
            _WIDTH,
            _HEIGHT,
            mode=Interpolation.NEAREST,
            oob=OutOfBounds.REPLICATE,
        )
    elif style_id == _NARROW_ID:
        padded = pad(image, 0, 3, 0, 3, fill=_BACKGROUND)
        image = affine(
            padded,
            [[1.25, 0.0, 0.125], [0.0, 1.0, 0.0]],
            _WIDTH,
            _HEIGHT,
            mode=Interpolation.NEAREST,
            oob=OutOfBounds.REPLICATE,
        )
    elif style_id in (_SLANT_ID, _BACKWARD_SLANT_ID):
        padded = pad(image, 0, 3, 0, 3, fill=_BACKGROUND)
        shear = 0.25 if style_id == _SLANT_ID else -0.25
        translation = 0.125 if style_id == _SLANT_ID else 5.875
        image = affine(
            padded,
            [[1.0, shear, translation], [0.0, 1.0, 0.0]],
            _WIDTH,
            _HEIGHT,
            mode=Interpolation.NEAREST,
            oob=OutOfBounds.REPLICATE,
        )
    png = encode_png(image)
    if len(png) > 4096:
        raise ValueError("png-size-limit-exceeded")
    return ShardRecord(
        item_id,
        family_id,
        style_id,
        split,
        label,
        variant,
        bytes(source),
        png,
        sha256(png).hexdigest(),
    )


def iter_style_shard(family_id: str, style_id: str) -> Iterator[ShardRecord]:
    """Yield one 100-image label-major TRAIN shard without retaining the shard."""
    yield from _iter_style_shard(family_id, style_id, split="train")


def iter_development_style_shard(
    family_id: str, style_id: str
) -> Iterator[ShardRecord]:
    """Yield one 100-image label-major shard of authored development geometry."""
    yield from _iter_style_shard(family_id, style_id, split="development")


def _iter_style_shard(
    family_id: str, style_id: str, *, split: str
) -> Iterator[ShardRecord]:
    if type(style_id) is not str:
        raise TypeError("style_id must be a built-in string")
    if len(style_id) not in (4, 6, 7, 13, 14):
        raise ValueError("invalid-style-id-length")
    if family_split(family_id) != split or style_id not in STYLE_SLOTS:
        raise ValueError(f"unsupported-{split}-style-shard")
    family_centerlines(family_id, 0)
    for label in range(10):
        for variant in range(_VARIANT_COUNT):
            yield _record(family_id, label, variant, style_id, split=split)


def regenerate_shard_record(item_id: str) -> ShardRecord:
    """Regenerate one TRAIN shard row from its canonical ID with strict bounds."""
    return _regenerate_shard_record(item_id, split="train")


def regenerate_development_shard_record(item_id: str) -> ShardRecord:
    """Regenerate one development shard row from its canonical ID."""
    return _regenerate_shard_record(item_id, split="development")


def _regenerate_shard_record(item_id: str, *, split: str) -> ShardRecord:
    if type(item_id) is not str:
        raise TypeError("item_id must be a built-in string")
    if len(item_id) not in (62, 64, 65, 71, 72):
        raise ValueError("invalid-shard-item-id-length")
    parts = item_id.split("/")
    if (
        len(parts) != 5
        or parts[0] != "procedural-digits-v1"
        or parts[2] not in STYLE_SLOTS
    ):
        raise ValueError("invalid-shard-item-id")
    family_id, digit_part, variant_part = parts[1], parts[3], parts[4]
    if not digit_part.startswith("digit-") or not variant_part.startswith("variant-"):
        raise ValueError("invalid-shard-item-id")
    try:
        label, variant = int(digit_part[6:]), int(variant_part[8:])
    except ValueError as error:
        raise ValueError("invalid-shard-item-id") from error
    if (
        digit_part != f"digit-{label}"
        or variant_part != f"variant-{variant}"
        or not 0 <= label < 10
        or not 0 <= variant < 10
    ):
        raise ValueError("invalid-shard-item-id")
    if family_split(family_id) != split:
        raise ValueError(f"unsupported-{split}-style-shard")
    return _record(family_id, label, variant, parts[2], split=split)
