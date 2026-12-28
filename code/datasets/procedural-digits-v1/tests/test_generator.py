"""Public contract tests for the first deterministic digit source family."""

from __future__ import annotations

from collections import Counter

from image_codec_png import decode_png

from procedural_digits_v1 import generate_records, regenerate_record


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
    assert [record.png_bytes for record in records] == [
        record.png_bytes for record in again
    ]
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
    assert first.data[(3 * 24 + 4) * 4 : (3 * 24 + 4) * 4 + 3] == b"\x00\x00\x00"
    assert first.data[3:4] == b"\xff"


def test_source_payload_literal_and_single_record_regeneration() -> None:
    expected_source = bytes.fromhex(
        "00 00 fe ff 03 09 07 05 0f 05 10 08 10 10 0f 13 07 13 06 10 06 08 07 05"
    )
    expected_png_sha256 = (
        "efbb5ef3daca0690656860bcc4bb20119b0f8e5991f817fa8a690932ede9056a"
    )
    record = regenerate_record("procedural-digits-v1/digit-0/variant-0")
    assert record.source_payload == expected_source
    assert record.sha256 == expected_png_sha256
    assert record == generate_records()[0]
    assert (
        regenerate_record("procedural-digits-v1/digit-1/variant-7")
        == generate_records()[17]
    )


def test_single_record_regeneration_rejects_noncanonical_ids() -> None:
    for item_id in (
        "",
        "../digit-0/variant-0",
        "procedural-digits-v1/digit-00/variant-0",
        "procedural-digits-v1/digit-0/variant-00",
        "procedural-digits-v1/digit-10/variant-0",
        "procedural-digits-v1/digit-0/variant-10",
        "procedural-digits-v1/digit-0/variant-0/extra",
    ):
        try:
            regenerate_record(item_id)
        except ValueError:
            pass
        else:
            raise AssertionError(f"accepted noncanonical item ID: {item_id!r}")


def test_single_record_regeneration_rejects_wrong_id_length_first() -> None:
    valid_id = "procedural-digits-v1/digit-0/variant-0"
    assert len(valid_id) == 38
    try:
        regenerate_record(valid_id + " ")
    except ValueError as error:
        assert str(error) == "invalid-item-id-length"
    else:
        raise AssertionError("accepted an ID with one extra character")
