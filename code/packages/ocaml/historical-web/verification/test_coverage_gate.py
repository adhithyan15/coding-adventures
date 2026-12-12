"""Synthetic controls pin the coverage threshold and source filter."""

import unittest

from check_coverage import coverage_counts, passes_gate


class CoverageGateTests(unittest.TestCase):
    def test_under_floor_is_rejected(self):
        self.assertFalse(passes_gate(9_499, 10_000))

    def test_exact_floor_is_accepted(self):
        self.assertTrue(passes_gate(95, 100))

    def test_source_must_be_the_native_parser(self):
        self.assertIsNone(coverage_counts("99.99 % 999/1000 src/unrelated.ml\n"))

    def test_parser_summary_percentage_is_read(self):
        report = "97.12 % 439/452 src/coding_adventures_historical_web.ml\n"
        self.assertEqual(coverage_counts(report), (439, 452))

    def test_zero_points_is_rejected(self):
        self.assertFalse(passes_gate(0, 0))


if __name__ == "__main__":
    unittest.main()
