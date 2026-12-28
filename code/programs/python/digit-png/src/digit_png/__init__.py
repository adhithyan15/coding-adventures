"""Deterministic 8×8 feature extraction and two-prototype PNG classification.

The code is arranged as a small pipeline: check bounds, decode an opaque
image, use perceptual thresholding to find ink, crop and scale the ink, then
place it on a fixed canvas. Each stage has a visible limit so callers can
reason about the maximum work performed.
"""

from __future__ import annotations

from image_codec_png import decode_png
from image_geometric_transforms import Interpolation, crop, pad, scale
from image_point_ops import GreyscaleMethod, greyscale, invert, threshold
from matrix import Matrix
from pixel_container import pixel_at

__all__ = ["classify_png", "extract_png_features"]

_MAX_BYTES = 8192
_MAX_PIXELS = 1024
_MAX_DIMENSION = 32
_CANVAS = 8
_INK_BOX = 6


def _features_for(data: bytes) -> tuple[int, ...]:
    """Build one bounded feature vector using the specified image pipeline."""
    if type(data) is not bytes:
        raise ValueError("PNG input must be bytes")
    if len(data) > _MAX_BYTES:
        raise ValueError("PNG input exceeds 8192 bytes")

    # The codec enforces the pixel ceiling while parsing IHDR, before allocating
    # the decoded image. The separate dimension check defines our API's shape.
    image = decode_png(data, max_pixels=_MAX_PIXELS)
    if image.width > _MAX_DIMENSION or image.height > _MAX_DIMENSION:
        raise ValueError("PNG dimensions exceed 32 by 32")
    if any(image.data[offset] != 255 for offset in range(3, len(image.data), 4)):
        raise ValueError("PNG must be fully opaque")

    # Rec. 709 grayscale is computed in linear light and re-encoded to sRGB.
    # Thresholding that grayscale at 128 makes encoded mid-green (160) white;
    # then inversion turns only dark strokes into white foreground ink.
    grayscale = greyscale(image, GreyscaleMethod.REC709)
    binary = invert(threshold(grayscale, 128))
    ink_x: list[int] = []
    ink_y: list[int] = []
    for y in range(binary.height):
        for x in range(binary.width):
            if pixel_at(binary, x, y)[0] == 255:
                ink_x.append(x)
                ink_y.append(y)
    if not ink_x:
        raise ValueError("PNG contains no ink")

    left, right = min(ink_x), max(ink_x)
    top, bottom = min(ink_y), max(ink_y)
    tight = crop(binary, left, top, right - left + 1, bottom - top + 1)
    longest = max(tight.width, tight.height)
    scaled_width = max(1, (tight.width * _INK_BOX * 2 + longest) // (2 * longest))
    scaled_height = max(1, (tight.height * _INK_BOX * 2 + longest) // (2 * longest))
    # A 1-pixel dimension can only round up to 1; clamp defensively to the box.
    scaled_width = min(_INK_BOX, scaled_width)
    scaled_height = min(_INK_BOX, scaled_height)
    resized = scale(tight, scaled_width, scaled_height, Interpolation.NEAREST)

    # floor division puts an odd spare pixel at the right/bottom edge. The
    # repository pad operation applies those margins with an opaque black fill.
    x_offset = (_CANVAS - scaled_width) // 2
    y_offset = (_CANVAS - scaled_height) // 2
    canvas = pad(
        resized,
        y_offset,
        _CANVAS - scaled_width - x_offset,
        _CANVAS - scaled_height - y_offset,
        x_offset,
        fill=(0, 0, 0, 255),
    )

    return tuple(
        int(pixel_at(canvas, x, y)[0] == 255)
        for y in range(_CANVAS)
        for x in range(_CANVAS)
    )


def extract_png_features(data: bytes) -> tuple[int, ...]:
    """Return 64 row-major binary features for one bounded opaque PNG."""
    return _features_for(data)


def _squared_distance(left: tuple[int, ...], right: tuple[int, ...]) -> int:
    """Use Matrix row vectors for the difference, then sum squared entries."""
    delta = Matrix([list(left)]) - Matrix([list(right)])
    return int(sum(value * value for value in delta.data[0]))


def classify_png(query: bytes, zero: bytes, one: bytes) -> tuple[str, tuple[int, int]]:
    """Classify a PNG against explicit 0 and 1 prototypes, abstaining on ties.

    The returned distances are ``(distance_to_zero, distance_to_one)``.
    """
    query_features = _features_for(query)
    zero_features = _features_for(zero)
    one_features = _features_for(one)
    distances = (
        _squared_distance(query_features, zero_features),
        _squared_distance(query_features, one_features),
    )
    if distances[0] == distances[1]:
        return "abstain", distances
    return ("0" if distances[0] < distances[1] else "1"), distances
