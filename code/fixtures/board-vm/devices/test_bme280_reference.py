"""Tests for ``bme280_reference.py`` and the vectors it produced.

Three questions, each answered without trusting the reference to check itself:

1. Does the committed vector file still say what the reference computes?
2. For readings a real part could give, do the integers agree with the data
   sheet's *floating-point* formulas, written out separately below?
3. For hostile inputs, is the error kind the one written by hand here?

The data sheet's worked example anchors temperature (25.08 degC) and, within
the 32-bit form's stated accuracy, pressure (100653.27 Pa).
"""

from __future__ import annotations

import json
import unittest
from pathlib import Path

import bme280_reference as ref

VECTORS = json.loads(
    (Path(__file__).resolve().parent / "bme280_vectors.json").read_text(
        encoding="utf-8"
    )
)["vectors"]


def by_name(start: str) -> dict:
    return next(v for v in VECTORS if v["name"].startswith(start))


def run(vector: dict) -> dict:
    try:
        return ref.compensate(
            vector["calibration"], vector["adc_t"], vector["adc_p"], vector["adc_h"]
        )
    except ref.DeviceError as error:
        return {"error": error.kind}


def floating(cal: dict, adc_t: int, adc_p: int, adc_h: int) -> tuple:
    """The data sheet's double-precision formulas: degC, Pa, %RH."""
    var1 = (adc_t / 16384.0 - cal["dig_T1"] / 1024.0) * cal["dig_T2"]
    var2 = (adc_t / 131072.0 - cal["dig_T1"] / 8192.0) ** 2 * cal["dig_T3"]
    t_fine = var1 + var2
    var1 = t_fine / 2.0 - 64000.0
    var2 = var1 * var1 * cal["dig_P6"] / 32768.0
    var2 = var2 + var1 * cal["dig_P5"] * 2.0
    var2 = var2 / 4.0 + cal["dig_P4"] * 65536.0
    var1 = (cal["dig_P3"] * var1 * var1 / 524288.0 + cal["dig_P2"] * var1) / 524288.0
    var1 = (1.0 + var1 / 32768.0) * cal["dig_P1"]
    p = 1048576.0 - adc_p
    p = (p - var2 / 4096.0) * 6250.0 / var1
    var1 = cal["dig_P9"] * p * p / 2147483648.0
    var2 = p * cal["dig_P8"] / 32768.0
    p = p + (var1 + var2 + cal["dig_P7"]) / 16.0
    h = t_fine - 76800.0
    h = (adc_h - (cal["dig_H4"] * 64.0 + cal["dig_H5"] / 16384.0 * h)) * (
        cal["dig_H2"]
        / 65536.0
        * (
            1.0
            + cal["dig_H6"] / 67108864.0 * h * (1.0 + cal["dig_H3"] / 67108864.0 * h)
        )
    )
    h = h * (1.0 - cal["dig_H1"] * h / 524288.0)
    return t_fine / 5120.0, p, min(max(h, 0.0), 100.0)


# Written by hand, not read from the file: what each hostile vector must give.
# ``calibration`` is what ``open`` says and nothing else says; a step that
# does not fit during a read is ``reading_out_of_range``.
ERRORS = {
    "temperature skipped": "not_ready",
    "pressure skipped": "not_ready",
    "humidity skipped": "not_ready",
    "temperature below the range": "reading_out_of_range",
    "temperature above the range": "reading_out_of_range",
    "pressure above the range": "reading_out_of_range",
    "pressure below the range": "reading_out_of_range",
    "raw pressure at its maximum": "reading_out_of_range",
    "blank calibration, every byte 0x00": "calibration",
    "blank calibration, every byte 0xFF": "calibration",
    "every calibration value at its maximum": "reading_out_of_range",
    "every calibration value at its minimum": "calibration",  # dig_P1 is 0
    "dig_P1 zero": "calibration",
    "dig_P1 of one, at room temperature": "reading_out_of_range",
    "dig_P1 of one, warmer": "reading_out_of_range",
    "dig_T2 at maximum": "reading_out_of_range",
    "dig_P4 at maximum": "reading_out_of_range",
    "dig_P4 at minimum": "reading_out_of_range",
    "dig_H2 at maximum": "reading_out_of_range",
    "a calibration value its register cannot hold": "calibration",
}


class Vectors(unittest.TestCase):
    def test_the_file_matches_the_reference(self) -> None:
        for vector in VECTORS:
            with self.subTest(vector["name"]):
                self.assertEqual(run(vector), vector["expect"])

    def test_names_are_unique(self) -> None:
        names = [v["name"] for v in VECTORS]
        self.assertEqual(len(names), len(set(names)))

    def test_every_error_vector_has_a_hand_written_kind(self) -> None:
        failing = [v for v in VECTORS if "error" in v["expect"]]
        self.assertEqual(len(failing), len(ERRORS))
        for start, kind in ERRORS.items():
            with self.subTest(start):
                self.assertEqual(by_name(start)["expect"], {"error": kind})

    def test_the_data_sheet_worked_example(self) -> None:
        got = by_name("data sheet worked example")["expect"]
        self.assertEqual(got["temperature"], 2508)
        # The 32-bit form is accurate to about 1 Pa (1 sigma); allow 3.
        self.assertLessEqual(abs(got["pressure"] - 100653.27), 3)

    def test_plausible_readings_agree_with_the_floating_point_formulas(self) -> None:
        plausible = [v for v in VECTORS if v["plausible"]]
        self.assertGreaterEqual(len(plausible), 5)
        for vector in plausible:
            with self.subTest(vector["name"]):
                t, p, h = floating(
                    vector["calibration"],
                    vector["adc_t"],
                    vector["adc_p"],
                    vector["adc_h"],
                )
                got = vector["expect"]
                self.assertLessEqual(abs(got["temperature"] / 100 - t), 0.02)
                # Largest difference seen in these vectors: 3.7 Pa, when cold.
                self.assertLessEqual(abs(got["pressure"] - p), 5)
                self.assertLessEqual(abs(got["humidity"] / 1000 - h), 0.01)

    def test_humidity_is_clamped_not_refused(self) -> None:
        self.assertEqual(by_name("humidity clamped at 0")["expect"]["humidity"], 0)
        top = by_name("humidity clamped at 100")["expect"]["humidity"]
        self.assertEqual(top, 100000)

    def test_a_wrapped_pressure_is_never_returned(self) -> None:
        # In C the unsigned steps wrap and still return a number.  Here the
        # same inputs must be an error, whatever that number would have been.
        for start in ("dig_P4 at maximum", "dig_P4 at minimum", "raw pressure"):
            self.assertNotIn("pressure", by_name(start)["expect"])


class Checks(unittest.TestCase):
    def test_width_checks(self) -> None:
        self.assertEqual(ref.s32(-(2**31)), -(2**31))
        self.assertEqual(ref.u32(2**32 - 1), 2**32 - 1)
        for check, bad in ((ref.s32, 2**31), (ref.s32, -(2**31) - 1),
                           (ref.u32, -1), (ref.u32, 2**32)):  # fmt: skip
            with self.assertRaises(ref.DeviceError) as caught:
                check(bad)
            self.assertEqual(caught.exception.kind, "reading_out_of_range")

    def test_calibration_is_raised_only_by_the_open_check(self) -> None:
        # Every vector that expects ``calibration`` fails the open check, and
        # every other vector passes it: no read step can raise that kind.
        for vector in VECTORS:
            with self.subTest(vector["name"]):
                refused = vector["expect"] == {"error": "calibration"}
                try:
                    ref.check_calibration(vector["calibration"])
                except ref.DeviceError as error:
                    self.assertEqual(error.kind, "calibration")
                    self.assertTrue(refused)
                else:
                    self.assertFalse(refused)

    def test_a_zero_divisor_is_refused_before_the_division(self) -> None:
        vector = by_name("dig_P1 of one, warmer")
        cal = vector["calibration"]
        t_fine = ref.fine_temperature(cal, vector["adc_t"])
        with self.assertRaises(ref.DeviceError) as caught:
            ref.pressure(cal, t_fine, vector["adc_p"])
        self.assertEqual(caught.exception.kind, "reading_out_of_range")
        self.assertIn("divisor is 0", str(caught.exception))

    def test_one_byte_short_of_blank_is_not_blank(self) -> None:
        cal = dict(by_name("blank calibration, every byte 0xFF")["calibration"])
        cal["dig_H6"] = 0
        ref.check_calibration(cal)
        cal = dict.fromkeys(ref.CALIBRATION, 0)
        cal["dig_P1"] = 1
        ref.check_calibration(cal)

    def test_shifts_floor_negative_values(self) -> None:
        # The whole file relies on this: -1 >> 1 is -1, not 0.
        self.assertEqual(-1 >> 1, -1)
        self.assertEqual(ref.temperature(-52), (-52 * 5 + 128) >> 8)
        self.assertEqual(ref.temperature(-52), -1)

    def test_the_large_pressure_branch(self) -> None:
        # p >= 2^31 before the division: the data sheet's other branch.
        cal = by_name("room")["calibration"]
        t_fine = ref.fine_temperature(cal, 532000)
        low, high = ref.pressure(cal, t_fine, 200000), ref.pressure(cal, t_fine, 0)
        # Both branches give a pressure, and less raw count means more pressure.
        self.assertGreater(high, low)
        self.assertGreater(low, 110000)


if __name__ == "__main__":
    unittest.main()
