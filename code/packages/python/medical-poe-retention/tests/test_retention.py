"""Enumerate actual production-sized population coverage and failure controls."""

import random
import unittest

from medical_poe_retention import NegativeCount, plan, retained


def callbacks(seed):
    rng = random.Random(seed)

    def permutation(values):
        result = list(values)
        rng.shuffle(result)
        return result

    def repeated(values, count):
        return [rng.choice(values) for _ in range(count)]

    return permutation, repeated


class RetentionTests(unittest.TestCase):
    def test_full_production_coverage_and_every_tail_batch(self):
        old = (True,) * 18000 + (False,) * 4000
        new = (True,) * 16000 + (False,) * 12000
        result = plan(old, new, *callbacks(19463))
        self.assertEqual(len(result.order), 256000)
        self.assertEqual(set(result.order[:50000]), set(range(50000)))
        self.assertEqual(result.coverage_step, 1563)
        self.assertEqual(result.alignment_repeats, 16)
        self.assertEqual(result.pool_sizes, (18000, 4000, 16000, 12000))
        self.assertEqual(result.tail_draws, (82432, 41184, 41184, 41184))
        flags = old + new
        for n, offset in enumerate(range(result.coverage_step * 32, len(result.order), 32)):
            expected = (0, 0, 1, 2, 3)[n % 5]
            for index in result.order[offset : offset + 32]:
                self.assertEqual((0 if index < len(old) else 2) + (not flags[index]), expected)
        self.assertEqual(result, plan(old, new, *callbacks(19463)))

    def test_small_aligned_coverage_and_budget_validation(self):
        result = plan((True, False), (True, False), *callbacks(1), steps=1, batch_size=4)
        self.assertEqual(result.alignment_repeats, 0)
        self.assertEqual(result.tail_draws, (0, 0, 0, 0))
        for old, new, steps, batch in (
            ((), (True, False), 1, 4),
            ((True,), (True, False), 1, 4),
            ((True, False), (True, False), 1, 1),
            ((1, False), (True, False), 1, 4),
            ((True, False), (True, False), True, 4),
            ((True, False), (True, False), 1, 0),
            ((True, False), (True, False), 1, 129),
            ((True, False), (True, False), 2000001, 1),
        ):
            with self.assertRaises(ValueError):
                plan(old, new, *callbacks(1), steps=steps, batch_size=batch)

    def test_corrupted_callbacks_fail_without_retrying(self):
        good, repeats = callbacks(1)
        with self.assertRaises(ValueError):
            plan((True, False), (True, False), None, repeats)
        for bad in (
            lambda values: [],
            lambda values: [0] * len(values),
            lambda values: [True] * len(values),
            lambda values: iter(values),
            lambda values: list(range(100, 100 + len(values))),
        ):
            with self.assertRaises(ValueError):
                plan((True, False), (True, False), bad, repeats, steps=3, batch_size=3)
        for bad in (
            lambda values, count: [],
            lambda values, count: [100] * count,
            lambda values, count: [True] * count,
            lambda values, count: iter([0] * count),
        ):
            with self.assertRaises(ValueError):
                plan((True, False), (True, False), good, bad, steps=3, batch_size=3)

    def test_separate_clinical_populations_and_exact_one_point_boundary(self):
        keys = ("old_all", "fresh_all", "old_clinical", "fresh_clinical")
        parent = {k: NegativeCount(100, 3) for k in keys}
        current = {k: NegativeCount(100, 4) for k in keys}
        self.assertTrue(retained(0.85, 0.85, current, parent))
        self.assertFalse(retained(0.82, 0.85, current, parent))
        for bad in (NegativeCount(100, 5), NegativeCount(0, 0), NegativeCount(99, 3)):
            self.assertFalse(retained(0.85, 0.85, {**current, "old_clinical": bad}, parent))
        self.assertFalse(
            retained(0.85, 0.85, current, {**parent, "fresh_clinical": NegativeCount(0, 0)})
        )
        self.assertEqual(NegativeCount(0, 0).rate, None)
        self.assertAlmostEqual(NegativeCount(100, 3).rate, 0.03)
        for counts in ((True, 0), (1, True), (-1, 0), (2, 3), (1, -1)):
            with self.assertRaises(ValueError):
                NegativeCount(*counts)
        for a, b in (
            (float("nan"), 0.8),
            (0.8, float("inf")),
            (True, 0.8),
            (-0.1, 0.8),
            (0.8, 1.1),
        ):
            with self.assertRaises(ValueError):
                retained(a, b, current, parent)
        for altered in (
            None,
            {},
            {**current, "extra": NegativeCount(1, 0)},
            {**current, "old_all": "bad"},
        ):
            with self.assertRaises(ValueError):
                retained(0.8, 0.8, altered, parent)


if __name__ == "__main__":
    unittest.main()
