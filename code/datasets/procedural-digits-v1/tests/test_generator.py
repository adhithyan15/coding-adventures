"""Public contract tests for the first deterministic digit source family."""

from __future__ import annotations

from collections import Counter

from image_codec_png import decode_png
from procedural_digits_v1 import generate_records


def test_public_generator_is_balanced_ordered_opaque_and_reproducible() -> None:
    records = generate_records()
    again = generate_records()

    assert len(records) == 100
    assert [(record.label, record.variant) for record in records] == [
        (digit, variant) for digit in range(10) for variant in range(10)
    ]
    assert Counter(record.label for record in records) == dict.fromkeys(range(10), 10)
    assert [record.item_id for record in records] == [
        f"procedural-digits-v1/digit-{digit}/variant-{variant}"
        for digit in range(10)
        for variant in range(10)
    ]
    assert [record.png_bytes for record in records] == [record.png_bytes for record in again]
    assert [record.sha256 for record in records] == [record.sha256 for record in again]

    decoded = [decode_png(record.png_bytes) for record in records]
    assert all(image.width == 24 and image.height == 24 for image in decoded)
    assert all(len(record.png_bytes) <= 4096 for record in records)
    assert all(record.source_payload != record.png_bytes for record in records)
    assert all(len(record.source_payload) > 0 for record in records)
    assert all(pixel == 255 for image in decoded for pixel in image.data[3::4])

    shapes = {record.label: set() for record in records}
    for record, image in zip(records, decoded, strict=True):
        shapes[record.label].add(bytes(image.data))
    for left in range(10):
        for right in range(left + 1, 10):
            assert shapes[left].isdisjoint(shapes[right])


def test_literal_stroke_anchors_are_present() -> None:
    records = generate_records()
    first = decode_png(records[0].png_bytes)
    assert first.data[(12 * 24 + 12) * 4 : (12 * 24 + 12) * 4 + 3] == b"\x00\x00\x00"
    assert first.data[3:4] == b"\xff"
