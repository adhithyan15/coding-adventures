"""Synthetic fixtures pin the two-prototype classifier's public contract."""

from __future__ import annotations

import unittest

from image_codec_png import encode_png
from pixel_container import create_pixel_container, set_pixel
from digit_png import classify_png, extract_png_features


def synthetic_png(rows: tuple[str, ...], colors: dict[str, tuple[int, int, int, int]] | None = None) -> bytes:
    """Encode rows of symbolic pixels without checking in binary fixtures."""
    palette = colors or {"#": (0, 0, 0, 255), ".": (255, 255, 255, 255)}
    image = create_pixel_container(len(rows[0]), len(rows))
    for y, row in enumerate(rows):
        for x, symbol in enumerate(row):
            set_pixel(image, x, y, *palette[symbol])
    return encode_png(image)


class DigitPngTests(unittest.TestCase):
    def test_blue_center_and_green_sides_use_rec709_literal_oracle(self) -> None:
        ring = synthetic_png((".....", ".###.", ".#.#.", ".###.", "....."))
        stroke = synthetic_png((".....", "..#..", "..#..", "..#..", "....."))
        # Dark blue center and green sides: average RGB loses the dark center,
        # while Rec. 709 correctly treats it as ink. Values are literal oracle.
        query = synthetic_png(
            (".....", ".###.", ".#.#.", ".###.", "....."),
            {"#": (0, 0, 255, 255), ".": (0, 255, 0, 255)},
        )
        expected_ring = tuple(int(v) for row in ("00", "7e", "7e", "66", "66", "7e", "7e", "00") for v in format(int(row, 16), "08b"))
        expected_stroke = tuple(int(v) for row in ("00", "18", "18", "18", "18", "18", "18", "00") for v in format(int(row, 16), "08b"))
        self.assertEqual(extract_png_features(ring), expected_ring)
        self.assertEqual(extract_png_features(stroke), expected_stroke)
        self.assertEqual(extract_png_features(query), expected_ring)
        self.assertEqual(classify_png(query, stroke, ring), ("1", (28, 0)))

    def test_tie_abstains(self) -> None:
        same = synthetic_png(("#",))
        self.assertEqual(classify_png(same, same, same), ("abstain", (0, 0)))

    def test_rejects_blank_and_nonopaque(self) -> None:
        blank = synthetic_png(("...", "..."))
        translucent = synthetic_png(("#",), {"#": (0, 0, 0, 127), ".": (255, 255, 255, 255)})
        with self.assertRaises(ValueError):
            extract_png_features(blank)
        with self.assertRaises(ValueError):
            extract_png_features(translucent)

    def test_rejects_byte_cap_and_dimensions(self) -> None:
        small = synthetic_png(("#",))
        with self.assertRaises(ValueError):
            extract_png_features(small + bytes(8193))
        oversized = synthetic_png(tuple("#" + "." * 32 for _ in range(1)))
        with self.assertRaises(ValueError):
            extract_png_features(oversized)

    def test_invalid_png_and_bad_types(self) -> None:
        with self.assertRaises(ValueError):
            extract_png_features(b"not PNG")
        with self.assertRaises(ValueError):
            extract_png_features(bytearray(b"bad"))  # type: ignore[arg-type]


if __name__ == "__main__":
    unittest.main()
