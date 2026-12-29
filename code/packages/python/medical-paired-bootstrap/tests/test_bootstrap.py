import unittest

from medical_paired_bootstrap import groups, paired_f1


def draw(count, round_index):
    return tuple((i + round_index) % count for i in range(count))


class Grouping(unittest.TestCase):
    def row(self, id, meaning, dependencies=(), role="old"):
        return dict(role=role, id=id, meaning=meaning, dependencies=dependencies)

    def test_transitive_mixed_and_case_grouping(self):
        rows = (
            self.row("singleA", "A", ("a",)),
            self.row("singleB", "B", ("b",)),
            self.row("mixed", "AB", ("a", "b")),
            self.row("case", "A"),
            self.row("other", "C"),
        )
        result = groups(rows)
        self.assertEqual(len(set(result[:4])), 1)
        self.assertNotEqual(result[0], result[4])
        renamed = tuple({**r, "id": str(i)} for i, r in enumerate(rows))
        self.assertEqual(result, groups(renamed))
        self.assertEqual(tuple(reversed(result)), groups(tuple(reversed(rows))))

    def test_conservative_empty_and_cross_population(self):
        rows = (self.row("neg1", "emptyMED"), self.row("neg2", "emptyMED", role="historical"))
        self.assertEqual(len(set(groups(rows))), 1)

    def test_closed_population(self):
        row = self.row("a", "A")
        for rows in (
            (),
            (row, row),
            ({**row, "extra": 1},),
            ({**row, "meaning": ""},),
            ({**row, "dependencies": ("x", "x")},),
            ({**row, "dependencies": ("a", "b", "c")},),
        ):
            with self.assertRaises(ValueError):
                groups(rows)

    def test_paired_bootstrap_includes_shared_sources_once(self):
        labels = groups((self.row("a", "A"), self.row("b", "A"), self.row("c", "C")))
        p = ((1, 0, 1), (1, 0, 1), (2, 0, 0))
        c = ((2, 0, 0), (2, 0, 0), (2, 0, 0))
        result = paired_f1(p, c, labels, draw=draw)
        self.assertEqual(result["groups"], 2)
        self.assertGreater(result["delta"], 0)
        self.assertEqual(result, paired_f1(p, c, labels, draw=draw))
        self.assertFalse(result["promotion_gate"])
        self.assertEqual(paired_f1(((0, 0, 0),), ((0, 0, 0),), (labels[0],), draw=draw)["delta"], 0)

    def test_counts_and_unmatched_fail(self):
        h = "a" * 64
        for args in (
            ((), (), ()),
            (((1, 0, 0),), (), (h,)),
            (((True, 0, 0),), ((1, 0, 0),), (h,)),
            (((1, 0, 0),), ((1, 0, 0),), ("invalid",)),
        ):
            with self.assertRaises(ValueError):
                paired_f1(*args, draw=draw)

    def test_provider_bounds_and_failure_before_any_fallback(self):
        counts = ((1, 0, 0),)
        for bad in (
            None,
            lambda n, r: [],
            lambda n, r: (),
            lambda n, r: (True,),
            lambda n, r: (1,),
            lambda n, r: (-1,),
        ):
            with self.assertRaises(ValueError):
                paired_f1(counts, counts, ("a" * 64,), draw=bad)

        def fail(count, round_index):
            raise RuntimeError("owned provider failure")

        with self.assertRaisesRegex(RuntimeError, "owned provider"):
            paired_f1(counts, counts, ("a" * 64,), draw=fail)

    def test_all_input_bounds(self):
        row = self.row("a", "A")
        for changed in (
            None,
            {**row, "role": 1},
            {**row, "id": ""},
            {**row, "meaning": "a" * 257},
            {**row, "dependencies": []},
            {**row, "dependencies": ("",)},
            {**row, "dependencies": (1,)},
            {**row, "dependencies": ("a" * 257,)},
        ):
            with self.assertRaises(ValueError):
                groups((changed,))
        with self.assertRaises(ValueError):
            groups([row])
        counts = ((1, 0, 0),)
        for p, c, g in (
            ([counts[0]], counts, ("a" * 64,)),
            (counts, [counts[0]], ("a" * 64,)),
            (counts, counts, ["a" * 64]),
            (((4097, 0, 0),), counts, ("a" * 64,)),
            (((-1, 0, 0),), counts, ("a" * 64,)),
            (((1, 0),), counts, ("a" * 64,)),
            (([1, 0, 0],), counts, ("a" * 64,)),
            (counts, counts, (1,)),
            (counts, counts, ("z" * 64,)),
        ):
            with self.assertRaises(ValueError):
                paired_f1(p, c, g, draw=draw)

    def test_gold_denominator_cannot_disappear_before_sampling(self):
        calls = []

        def observe(count, index):
            calls.append(index)
            return tuple(range(count))

        for candidate in (((1, 0, 0),), ((1, 0, 2),)):
            with self.assertRaisesRegex(ValueError, "gold count"):
                paired_f1(((1, 0, 1),), candidate, ("a" * 64,), draw=observe)
        self.assertEqual(calls, [])
        row = self.row("a", "A")
        oversized = {**row, **{f"extra-{i}": None for i in range(1000)}}
        with self.assertRaises(ValueError):
            groups((oversized,))
