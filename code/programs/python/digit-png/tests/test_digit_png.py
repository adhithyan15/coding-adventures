"""Synthetic fixtures pin the two-prototype classifier's public contract."""

from __future__ import annotations

import unittest

from image_codec_png import encode_png
from pixel_container import create_pixel_container, set_pixel

from digit_png import classify_png, extract_png_features


def synthetic_png(
    rows: tuple[str, ...],
    colors: dict[str, tuple[int, int, int, int]] | None = None,
) -> bytes:
    """Encode rows of symbolic pixels without checking in binary fixtures."""
    palette = colors or {"#": (0, 0, 0, 255), ".": (255, 255, 255, 255)}
    image = create_pixel_container(len(rows[0]), len(rows))
    for y, row in enumerate(rows):
        for x, symbol in enumerate(row):
            set_pixel(image, x, y, *palette[symbol])
    return encode_png(image)


def literal_bits(rows: tuple[str, ...]) -> tuple[int, ...]:
    """Expand byte-shaped row literals into a fixed 64-bit oracle."""
    return tuple(int(bit) for row in rows for bit in f"{int(row, 16):08b}")


class DigitPngTests(unittest.TestCase):
    def test_blue_center_and_green_sides_use_rec709_literal_oracle(self) -> None:
        ring = synthetic_png((".....", ".###.", ".#.#.", ".###.", "....."))
        stroke = synthetic_png((".....", "..#..", "..#..", "..#..", "....."))
        # Blue center column is dark by Rec. 709; six green side cells are
        # bright. A raw channel mean would make all nine interior cells ink.
        query = synthetic_png(
            (".....", ".g#g.", ".g#g.", ".g#g.", "....."),
            {"#": (0, 0, 255, 255), "g": (0, 255, 0, 255), ".": (255, 255, 255, 255)},
        )
        expected_ring = literal_bits(("00", "7e", "7e", "66", "66", "7e", "7e", "00"))
        expected_stroke = literal_bits(("00", "18", "18", "18", "18", "18", "18", "00"))
        self.assertEqual(extract_png_features(ring), expected_ring)
        self.assertEqual(extract_png_features(stroke), expected_stroke)
        self.assertEqual(extract_png_features(query), expected_stroke)
        self.assertEqual(classify_png(query, ring, stroke), ("1", (28, 0)))

    def test_mid_green_uses_linear_light_rec709_before_threshold(self) -> None:
        ring = synthetic_png((".....", ".###.", ".#.#.", ".###.", "....."))
        stroke = synthetic_png((".....", "..#..", "..#..", "..#..", "....."))
        # Linear Rec. 709 maps (0, 160, 0) to encoded gray about 136, so
        # these six side cells stay background. Encoded-byte luma maps them
        # to about 114 and would incorrectly turn the whole 3×3 area to ink.
        query = synthetic_png(
            (".....", ".g#g.", ".g#g.", ".g#g.", "....."),
            {"#": (0, 0, 0, 255), "g": (0, 160, 0, 255), ".": (255, 255, 255, 255)},
        )
        expected_stroke = literal_bits(("00", "18", "18", "18", "18", "18", "18", "00"))
        self.assertEqual(extract_png_features(query), expected_stroke)
        self.assertEqual(classify_png(query, ring, stroke), ("1", (28, 0)))

    def test_tie_abstains(self) -> None:
        same = synthetic_png(("#",))
        self.assertEqual(classify_png(same, same, same), ("abstain", (0, 0)))

    def test_rejects_blank_and_nonopaque(self) -> None:
        blank = synthetic_png(("...", "..."))
        translucent = synthetic_png(
            ("#",), {"#": (0, 0, 0, 127), ".": (255, 255, 255, 255)}
        )
        with self.assertRaises(ValueError):
            extract_png_features(blank)
        with self.assertRaises(ValueError):
            extract_png_features(translucent)

    def test_rejects_byte_cap_and_dimensions(self) -> None:
        small = synthetic_png(("#",))
        with self.assertRaises(ValueError):
            extract_png_features(small + bytes(8193))
        oversized_dimension = synthetic_png(("#" + "." * 32,))
        with self.assertRaises(ValueError):
            extract_png_features(oversized_dimension)
        oversized_pixel_count = synthetic_png(tuple("#" + "." * 32 for _ in range(32)))
        with self.assertRaises(ValueError):
            extract_png_features(oversized_pixel_count)

    def test_invalid_png_and_bad_types(self) -> None:
        with self.assertRaises(ValueError):
            extract_png_features(b"not PNG")
        with self.assertRaises(ValueError):
            extract_png_features(bytearray(b"bad"))  # type: ignore[arg-type]


if __name__ == "__main__":
    unittest.main()
