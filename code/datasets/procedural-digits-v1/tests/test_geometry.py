"""Public readback and independent uniqueness checks for authored geometry."""

from procedural_digits_v1.geometry import family_centerlines, geometry_fingerprint
from procedural_digits_v1.registry import AUTHORED_GEOMETRY_FAMILY_IDS, family_split


def _independent_signature(strokes: object) -> tuple[object, ...]:
    """Canonical test-side tuple oracle, independent of production hashing."""
    return tuple(tuple(tuple(point) for point in stroke) for stroke in strokes)  # type: ignore[union-attr]


def test_three_train_families_read_back_ten_complete_digit_designs() -> None:
    assert AUTHORED_GEOMETRY_FAMILY_IDS[:3] == (
        "geometry-family-00",
        "geometry-family-01",
        "geometry-family-02",
    )
    assert len(AUTHORED_GEOMETRY_FAMILY_IDS) == 14
    for family_id in AUTHORED_GEOMETRY_FAMILY_IDS:
        assert len({family_centerlines(family_id, digit) for digit in range(10)}) == 10
        assert len(geometry_fingerprint(family_id)) == 64


def test_authored_families_are_distinct_under_independent_geometry_oracle() -> None:
    signatures = {
        (family_id, digit): _independent_signature(family_centerlines(family_id, digit))
        for family_id in AUTHORED_GEOMETRY_FAMILY_IDS[:3]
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
    assert len(fingerprints) == 14
    assert geometry_fingerprint("geometry-family-00") == (
        "0f444b48dc2b154e0abe3d251da90f8976bbe211e9abb373e2405fb3c166879e"
    )


def test_geometry_lookup_rejects_unknown_family_and_label() -> None:
    for family_id, digit in (("geometry-family-99", 0), ("geometry-family-00", 10)):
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


def test_forward_slant_pairs_and_regenerates_with_independent_affine_oracle() -> None:
    from image_codec_png import decode_png
    from procedural_digits_v1.shards import iter_style_shard, regenerate_shard_record

    upright = tuple(iter_style_shard("geometry-family-00", "upright"))
    slanted = tuple(iter_style_shard("geometry-family-00", "forward-slant"))
    assert len(slanted) == 100
    assert [(r.label, r.variant) for r in slanted] == [
        (r.label, r.variant) for r in upright
    ]
    assert all(r.style_id == "forward-slant" and r.split == "train" for r in slanted)
    assert all(regenerate_shard_record(r.item_id) == r for r in slanted)
    assert all(len(r.png_bytes) <= 4096 for r in slanted)
    assert all(
        a.png_bytes != b.png_bytes for a, b in zip(upright, slanted, strict=True)
    )

    # Independent nearest-neighbor oracle: top rows shift right by one at y=3,
    # while the lower reference row remains anchored at the padded center.
    source = decode_png(upright[0].png_bytes)
    actual = decode_png(slanted[0].png_bytes)
    assert source.width == actual.width == 24
    assert source.height == actual.height == 24
    for y, shift in ((3, 2), (11, 0), (19, -2)):
        for x in range(24):
            sx = x - shift
            expected = (
                bytes(source.data[(y * 24 + sx) * 4 : (y * 24 + sx) * 4 + 4])
                if 0 <= sx < 24
                else b"\xff\xff\xff\xff"
            )
            got = bytes(actual.data[(y * 24 + x) * 4 : (y * 24 + x) * 4 + 4])
            assert got == expected


def test_families_03_and_04_have_complete_distinct_original_designs() -> None:
    from procedural_digits_v1.geometry import family_centerlines, geometry_fingerprint

    family_ids = ("geometry-family-03", "geometry-family-04")
    designs = {
        (family_id, digit): _independent_signature(family_centerlines(family_id, digit))
        for family_id in family_ids
        for digit in range(10)
    }
    assert len(set(designs.values())) == 20
    all_train_ids = tuple(f"geometry-family-{index:02}" for index in range(6))
    assert len({geometry_fingerprint(family_id) for family_id in all_train_ids}) == 6
    assert designs[("geometry-family-03", 0)][0][0] == (5, 4)
    assert designs[("geometry-family-04", 0)][0][0] == (12, 2)


def test_registry_lists_every_authored_train_family() -> None:
    from procedural_digits_v1.geometry import family_centerlines
    from procedural_digits_v1.registry import AUTHORED_GEOMETRY_FAMILY_IDS

    assert AUTHORED_GEOMETRY_FAMILY_IDS == tuple(
        f"geometry-family-{index:02}" for index in range(14)
    )
    assert all(
        family_centerlines(family_id, 0) for family_id in AUTHORED_GEOMETRY_FAMILY_IDS
    )


def test_backward_slant_pairs_and_matches_opposite_shear_oracle() -> None:
    from image_codec_png import decode_png
    from procedural_digits_v1.shards import iter_style_shard, regenerate_shard_record

    upright = tuple(iter_style_shard("geometry-family-00", "upright"))
    backward = tuple(iter_style_shard("geometry-family-00", "backward-slant"))
    assert len(backward) == 100
    assert all(r.style_id == "backward-slant" for r in backward)
    assert all(regenerate_shard_record(r.item_id) == r for r in backward)
    assert all(len(r.png_bytes) <= 4096 for r in backward)
    source = decode_png(upright[0].png_bytes)
    actual = decode_png(backward[0].png_bytes)
    for y, shift in ((3, -2), (11, 0), (19, 2)):
        for x in range(24):
            sx = x - shift
            expected = (
                bytes(source.data[(y * 24 + sx) * 4 : (y * 24 + sx) * 4 + 4])
                if 0 <= sx < 24
                else bytes((255, 255, 255, 255))
            )
            got = bytes(actual.data[(y * 24 + x) * 4 : (y * 24 + x) * 4 + 4])
            assert got == expected


def test_family_05_is_registered_and_has_ten_original_designs() -> None:
    from procedural_digits_v1.geometry import family_centerlines, geometry_fingerprint

    assert AUTHORED_GEOMETRY_FAMILY_IDS == tuple(
        f"geometry-family-{index:02}" for index in range(14)
    )
    designs = [family_centerlines("geometry-family-05", digit) for digit in range(10)]
    signatures = {_independent_signature(design) for design in designs}
    assert len(signatures) == 10
    all_fingerprints = {
        geometry_fingerprint(family_id) for family_id in AUTHORED_GEOMETRY_FAMILY_IDS
    }
    assert len(all_fingerprints) == 14
    assert designs[0][0][0] == (3, 12)


def test_narrow_shard_matches_independent_centered_scale_oracle() -> None:
    from image_codec_png import decode_png
    from procedural_digits_v1.shards import iter_style_shard, regenerate_shard_record

    upright = tuple(iter_style_shard("geometry-family-00", "upright"))
    narrow = tuple(iter_style_shard("geometry-family-00", "narrow"))
    assert len(narrow) == 100
    assert all(record.style_id == "narrow" for record in narrow)
    assert all(regenerate_shard_record(record.item_id) == record for record in narrow)
    assert all(
        len(record.item_id) == 64 and len(record.png_bytes) <= 4096 for record in narrow
    )
    source, actual = decode_png(upright[0].png_bytes), decode_png(narrow[0].png_bytes)
    for y in (3, 11, 19):
        for x in range(24):
            source_x = round(1.25 * x + 0.125 - 3)
            expected = (
                bytes(
                    source.data[(y * 24 + source_x) * 4 : (y * 24 + source_x) * 4 + 4]
                )
                if 0 <= source_x < 24
                else bytes((255, 255, 255, 255))
            )
            actual_pixel = bytes(actual.data[(y * 24 + x) * 4 : (y * 24 + x) * 4 + 4])
            assert actual_pixel == expected


def test_wide_style_preserves_ink_and_increases_glyph_width() -> None:
    from image_codec_png import decode_png
    from procedural_digits_v1.shards import iter_style_shard, regenerate_shard_record

    upright = tuple(iter_style_shard("geometry-family-00", "upright"))
    wide = tuple(iter_style_shard("geometry-family-00", "wide"))
    assert len(wide) == 100
    assert all(regenerate_shard_record(row.item_id) == row for row in wide)
    background = bytes((255, 255, 255, 255))
    for source_row, wide_row in zip(upright, wide, strict=True):
        src, out = decode_png(source_row.png_bytes), decode_png(wide_row.png_bytes)
        assert len(wide_row.item_id) == 62
        assert 0 < len(wide_row.png_bytes) <= 4096
        assert (out.width, out.height) == (24, 24)
        visible_columns = [
            i % 24 for i, channel in enumerate(src.data[::4]) if channel == 0
        ]
        left, right = min(visible_columns), max(visible_columns)
        numerator, denominator, source_left, start, width = wide_row.source_payload[
            -6:-1
        ]
        assert (numerator, denominator, source_left) == (6, 5, left)
        assert right - left + 1 < width <= 24
        assert 0 <= start <= 24 - width
        phase = int.from_bytes(wide_row.source_payload[-1:], signed=True)
        assert phase == 2 * (left % 5) - 5
        sample = [left + (10 * (x - start) + phase + 6) // 12 for x in range(24)]
        assert set(visible_columns).issubset(sample)

        for y in range(24):
            for x, source_x in enumerate(sample):
                source_offset = (y * 24 + source_x) * 4
                expected = (
                    bytes(src.data[source_offset : source_offset + 4])
                    if 0 <= source_x < 24
                    else background
                )
                output_offset = (y * 24 + x) * 4
                assert bytes(out.data[output_offset : output_offset + 4]) == expected


def test_wide_clamp_preserves_distinct_upright_placements() -> None:
    from image_codec_png import decode_png
    from procedural_digits_v1.shards import regenerate_shard_record

    prefix = "procedural-digits-v1/geometry-family-01"
    left_upright, right_upright = (
        regenerate_shard_record(f"{prefix}/upright/digit-0/variant-{variant}")
        for variant in (3, 4)
    )
    left_wide, right_wide = (
        regenerate_shard_record(f"{prefix}/wide/digit-0/variant-{variant}")
        for variant in (3, 4)
    )
    assert (
        decode_png(left_upright.png_bytes).data
        != decode_png(right_upright.png_bytes).data
    )
    assert decode_png(left_wide.png_bytes).data != decode_png(right_wide.png_bytes).data


def test_family_06_binds_ten_complete_original_train_geometries() -> None:
    from procedural_digits_v1.registry import family_split

    family_id = "geometry-family-06"
    assert family_split(family_id) == "train"
    designs = [family_centerlines(family_id, digit) for digit in range(10)]
    assert len({_independent_signature(design) for design in designs}) == 10
    assert all(
        len(stroke) >= 2 and all(0 <= x < 24 and 0 <= y < 24 for x, y in stroke)
        for design in designs
        for stroke in design
    )
    assert designs[0][0][0] == designs[0][0][-1] == (7, 5)
    assert designs[4][0][-1] == (20, 14)
    assert designs[7][1] == ((9, 12), (13, 12), (17, 11))
    assert family_id in AUTHORED_GEOMETRY_FAMILY_IDS


def test_family_07_binds_ten_original_train_designs() -> None:
    from procedural_digits_v1.registry import family_split

    family = "geometry-family-07"
    assert family_split(family) == "train"
    designs = tuple(family_centerlines(family, label) for label in range(10))
    assert len(set(designs)) == 10
    assert (
        len({geometry_fingerprint(name) for name in AUTHORED_GEOMETRY_FAMILY_IDS}) == 14
    )
    assert designs[0][0][0] == designs[0][0][-1] == (7, 11)
    assert len(designs[7]) == 1
    assert designs[7][0][-1] == (8, 20)
    assert len(designs[8]) == 2
    assert all(stroke[0] == stroke[-1] for stroke in designs[8])
    assert all(
        6 <= x <= 18 and 3 <= y <= 20
        for design in designs
        for stroke in design
        for x, y in stroke
    )


def test_family_08_is_registered_and_has_ten_original_designs() -> None:
    from procedural_digits_v1.registry import family_split

    family = "geometry-family-08"
    assert family in AUTHORED_GEOMETRY_FAMILY_IDS
    assert len(AUTHORED_GEOMETRY_FAMILY_IDS) == 14
    assert family_split(family) == "train"
    designs = tuple(family_centerlines(family, label) for label in range(10))
    assert len({_independent_signature(design) for design in designs}) == 10
    assert all(
        0 <= x < 24 and 0 <= y < 24
        for design in designs
        for stroke in design
        for x, y in stroke
    )
    assert designs[0][0][0] == (7, 3)
    assert len(designs[0]) == 2


def test_family_08_registry_count_and_all_prior_fingerprints() -> None:
    assert AUTHORED_GEOMETRY_FAMILY_IDS == tuple(
        f"geometry-family-{index:02}" for index in range(14)
    )
    assert (
        len({geometry_fingerprint(family) for family in AUTHORED_GEOMETRY_FAMILY_IDS})
        == 14
    )
    assert family_split("geometry-family-10") == "train"


def test_all_fourteen_train_families_have_independent_original_designs() -> None:
    signatures = {
        (family_id, label): _independent_signature(family_centerlines(family_id, label))
        for family_id in AUTHORED_GEOMETRY_FAMILY_IDS
        for label in range(10)
    }
    assert len(set(signatures.values())) == 140


def test_family_09_is_registered_with_ten_original_train_geometries() -> None:
    family = "geometry-family-09"
    assert family in AUTHORED_GEOMETRY_FAMILY_IDS
    assert family_split(family) == "train"
    designs = tuple(family_centerlines(family, label) for label in range(10))
    assert len({_independent_signature(design) for design in designs}) == 10
    assert len(geometry_fingerprint(family)) == 64
    assert all(
        0 <= x < 24 and 0 <= y < 24
        for design in designs
        for stroke in design
        for x, y in stroke
    )
    assert designs[0][0][0] == (6, 4)
    assert family_split("geometry-family-10") == "train"
    try:
        family_centerlines("geometry-family-99", 0)
    except ValueError as error:
        assert str(error) == "unknown-geometry-coordinate"
    else:
        raise AssertionError("accepted an unregistered geometry family")


def test_family_10_is_registered_with_ten_original_train_geometries() -> None:
    family = "geometry-family-10"
    assert family in AUTHORED_GEOMETRY_FAMILY_IDS
    assert family_split(family) == "train"
    designs = tuple(family_centerlines(family, label) for label in range(10))
    assert len({_independent_signature(design) for design in designs}) == 10
    assert all(
        len(stroke) >= 2 and all(0 <= x < 24 and 0 <= y < 24 for x, y in stroke)
        for design in designs
        for stroke in design
    )
    assert designs[0][0][0] == designs[0][0][-1] == (10, 3)
    assert len(designs[4]) == 2
    assert designs[7][1] == ((7, 12), (12, 13), (17, 11))
    assert family_split("geometry-family-11") == "train"
    try:
        family_centerlines("geometry-family-99", 0)
    except ValueError as error:
        assert str(error) == "unknown-geometry-coordinate"
    else:
        raise AssertionError("accepted an unregistered geometry family")


def test_family_11_is_registered_with_ten_original_train_geometries() -> None:
    family = "geometry-family-11"
    assert family in AUTHORED_GEOMETRY_FAMILY_IDS
    assert family_split(family) == "train"
    designs = tuple(family_centerlines(family, label) for label in range(10))
    assert len({_independent_signature(design) for design in designs}) == 10
    assert all(
        len(stroke) >= 2 and all(0 <= x < 24 and 0 <= y < 24 for x, y in stroke)
        for design in designs
        for stroke in design
    )
    assert designs[0][0][0] == designs[0][0][-1] == (12, 4)
    assert designs[7][1] == ((8, 11), (12, 12), (16, 12), (18, 11))
    assert len(designs[8]) == 2
    assert family_split("geometry-family-13") == "train"
    try:
        family_centerlines("geometry-family-99", 0)
    except ValueError as error:
        assert str(error) == "unknown-geometry-coordinate"
    else:
        raise AssertionError("accepted an unregistered geometry family")


def test_family_12_is_registered_with_ten_original_train_geometries() -> None:
    family = "geometry-family-12"
    assert family in AUTHORED_GEOMETRY_FAMILY_IDS
    assert family_split(family) == "train"
    designs = tuple(family_centerlines(family, label) for label in range(10))
    assert len({_independent_signature(design) for design in designs}) == 10
    assert all(
        len(stroke) >= 2 and all(0 <= x < 24 and 0 <= y < 24 for x, y in stroke)
        for design in designs
        for stroke in design
    )
    assert designs[0][0][0] == designs[0][0][-1] == (13, 3)
    flag, stem, foot = designs[1]
    assert flag[-1] == stem[0] == (13, 4)
    assert foot == ((7, 19), (11, 19), (16, 18))
    assert len(designs[8]) == 2


def test_family_13_is_registered_with_ten_original_train_geometries() -> None:
    family = "geometry-family-13"
    assert family in AUTHORED_GEOMETRY_FAMILY_IDS
    assert family_split(family) == "train"
    designs = tuple(family_centerlines(family, label) for label in range(10))
    assert len({_independent_signature(design) for design in designs}) == 10
    assert all(
        len(stroke) >= 2 and all(0 <= x < 24 and 0 <= y < 24 for x, y in stroke)
        for design in designs
        for stroke in design
    )
    assert designs[0][0][0] == designs[0][0][-1] == (8, 5)
    top, bottom = designs[3]
    assert top[-1] == bottom[0] == (11, 10)
    (figure_eight,) = designs[8]
    assert figure_eight.count((12, 11)) == 3
