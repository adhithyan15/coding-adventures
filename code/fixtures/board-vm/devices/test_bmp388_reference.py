"""Fixed-point BMP388 compensation versus the independent float polynomial."""

import struct
import unittest

import bmp388_reference as bmp


def floating(raw, temp, trim):
    # Bosch BMP388 data sheet, appendix A. Each coefficient is scaled once.
    t1, t2, t3, p1, p2, p3, p4, p5, p6, p7, p8, p9, p10, p11 = struct.unpack(
        "<HHbhhbbHHbbhbb", trim)
    delta = temp - 256 * t1
    t = delta * t2 / 2**30 + delta**2 * t3 / 2**48
    offset = p5 * 8 + t * p6 / 64 + t**2 * p7 / 256 + t**3 * p8 / 32768
    sens = ((p1 - 16384) / 2**20 + (p2 - 16384) * t / 2**29
            + p3 * t**2 / 2**32 + p4 * t**3 / 2**37)
    curve = (p9 + p10 * t) * raw**2 / 2**48 + p11 * raw**3 / 2**65
    return offset + sens * raw + curve, t


class TestBMP388(unittest.TestCase):
    def test_known_words(self):
        for raw, temp, pressure, centi in [
            (8200000, 8350000, 100758, 2475),
            (8200000, 5500000, 88272, -2435),
            (8100000, 7000000, 96806, 152),
            (8400000, 10400000, 105553, 5996),
            (8200000, 6912000, 94470, 0),
        ]:
            readings = bmp.registers(pressure=raw, temperature=temp)
            order = []

            def read(register):
                order.append(register)
                return readings[register]

            self.assertEqual(bmp.compensate(read), (pressure << 14) | (4000 + centi))
            self.assertEqual(order, list(range(4, 10)) + list(range(49, 70)))

    def test_fixed_point_error_on_fixture_grid(self):
        for raw in range(7800000, 8600001, 25000):
            for temp in range(5000000, 11000001, 100000):
                readings = bmp.registers(pressure=raw, temperature=temp)
                result = bmp.compensate(readings.__getitem__)
                pa, celsius = floating(raw, temp, bmp.TRIM)
                self.assertAlmostEqual(result >> 14, pa, delta=4)
                self.assertAlmostEqual(((result & 16383) - 4000) / 100, celsius, delta=0.01)

    def test_blank_and_extreme_refused(self):
        for fill in [0, 255]:
            self.assertEqual(bmp.compensate(bmp.registers(bytes([fill] * 21)).__getitem__), 0)
        for value in [0, 0xffffff]:
            registers = bmp.registers(pressure=value, temperature=value)
            self.assertEqual(bmp.compensate(registers.__getitem__), 0)
