"""Scientific counterexamples; no model, corpus or checkpoint dependency."""

import random
import unittest
from dataclasses import replace

from medical_reader_selection import Note, assess


def notes(upper, lower, lower_fp):
    result = []
    for mode in ("upper", "lower", "original", "mixed"):
        for i in range(128):
            correct = i < (upper if mode == "upper" else lower if mode == "lower" else 128)
            result.append(Note(f"{mode}-{i}", str(i), "fresh:" + mode, int(correct), 1, 1))
            result.append(
                Note(
                    f"{mode}-n{i}",
                    "n" + str(i),
                    "fresh:" + mode,
                    0,
                    0,
                    int(mode == "lower" and lower_fp),
                )
            )
    return tuple(result)


def draw(seed=7):
    rng = random.Random(seed)
    return lambda count: [rng.randrange(count) for _ in range(count)]


class SelectionTests(unittest.TestCase):
    def test_simultaneous_negative_gain_cannot_hide_positive_loss(self):
        parent, candidate = notes(0, 128, True), notes(128, 90, False)
        result = assess(parent, candidate, complete_coverage=True, resample=draw())
        self.assertFalse(result.eligible)
        self.assertTrue(dict(result.gates)["overall:fresh:lower"])
        self.assertTrue(dict(result.gates)["negative:fresh:lower"])
        self.assertFalse(dict(result.gates)["positive:fresh:lower"])

    def test_improvement_passes_and_deterministic_group_bounds(self):
        parent, candidate = notes(0, 128, True), notes(128, 128, False)
        result = assess(parent, candidate, complete_coverage=True, resample=draw())
        self.assertTrue(result.eligible)
        self.assertEqual(result.bounds.groups, 128)
        self.assertEqual((result.bounds.lower, result.bounds.upper), (1.0, 1.0))
        self.assertEqual(result, assess(parent, candidate, complete_coverage=True, resample=draw()))
        self.assertFalse(
            assess(parent, candidate, complete_coverage=False, resample=draw()).eligible
        )
        self.assertFalse(assess(parent, parent, complete_coverage=True, resample=draw()).eligible)
        bad = tuple(
            replace(n, predicted=1) if n.stratum == "fresh:original" and not n.gold else n
            for n in candidate
        )
        failed = assess(parent, bad, complete_coverage=True, resample=draw())
        self.assertFalse(dict(failed.gates)["negative:fresh:original"])
        self.assertFalse(failed.eligible)

    def test_missing_cases_and_insufficient_negative_or_semantic_population(self):
        parent, candidate = notes(0, 128, True), notes(128, 128, False)
        for p, c in (
            (parent[:256], candidate[:256]),
            (tuple(n for n in parent if n.gold), tuple(n for n in candidate if n.gold)),
            (
                tuple(replace(n, group="one") for n in parent),
                tuple(replace(n, group="one") for n in candidate),
            ),
        ):
            self.assertFalse(assess(p, c, complete_coverage=True, resample=draw()).eligible)

    def test_changed_population_duplicates_and_bad_resampling_fail(self):
        parent, candidate = notes(0, 128, True), notes(128, 128, False)
        for bad in (
            (replace(candidate[0], identifier="other"), *candidate[1:]),
            candidate[:-1],
            (candidate[0], candidate[0], *candidate[2:]),
            ("bad", *candidate[1:]),
        ):
            with self.assertRaises(ValueError):
                assess(parent, bad, complete_coverage=True, resample=draw())
        with self.assertRaises(ValueError):
            assess(
                (parent[0], parent[0], *parent[2:]),
                (candidate[0], candidate[0], *candidate[2:]),
                complete_coverage=True,
                resample=draw(),
            )
        for callback in (
            None,
            lambda count: [],
            lambda count: [True] * count,
            lambda count: [count] * count,
            lambda count: iter(range(count)),
        ):
            with self.assertRaises(ValueError):
                assess(parent, candidate, complete_coverage=True, resample=callback)
        with self.assertRaises(ValueError):
            assess(parent, candidate, complete_coverage=1, resample=draw())
        with self.assertRaises(ValueError):
            assess((), (), complete_coverage=True, resample=draw())

    def test_counts_and_population_labels_are_bounded(self):
        for args in (
            ("", "g", "s", 0, 0, 0),
            ("a", "", "s", 0, 0, 0),
            ("a", "g", "", 0, 0, 0),
            ("a" * 257, "g", "s", 0, 0, 0),
            ("a", "g", "s", True, 1, 1),
            ("a", "g", "s", 2, 1, 1),
            ("a", "g", "s", -1, 1, 1),
            ("a", "g", "s", 0, 129, 1),
        ):
            with self.assertRaises(ValueError):
                Note(*args)

    def test_nonconstant_bootstrap_interpolation_and_regression(self):
        parent = notes(0, 128, False)
        candidate = notes(40, 128, False)
        result = assess(parent, candidate, complete_coverage=True, resample=draw(52021))
        self.assertTrue(result.bounds.lower < result.bounds.upper)
        self.assertGreater(result.bounds.lower, 0)
        self.assertFalse(result.eligible)  # upper remains far below lower, despite a gain
        reversed_result = assess(candidate, parent, complete_coverage=True, resample=draw(52021))
        self.assertLess(reversed_result.bounds.upper, 0)


if __name__ == "__main__":
    unittest.main()
