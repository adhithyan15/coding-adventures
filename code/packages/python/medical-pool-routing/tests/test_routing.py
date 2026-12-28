"""Controls distinguish routing misses, blocked context and missing annotation."""
import unittest

from medical_pool_routing import Fact, Target, Window, dispatch_metrics, project

E = ("mycin", "medication_allergy")


class RoutingTests(unittest.TestCase):
    def test_utf8_source_and_partial_annotations(self):
        source = "感染症:\npatient on warfarin\nfever".encode()
        start = source.index(b"patient")
        end = source.index(b"\n", start)
        facts = (Fact(E[1], start, end, "patient on warfarin"),)
        windows = (Window(start, end), Window(end + 1, len(source)))
        targets = project(source, windows, facts, E, (E[1],))
        self.assertEqual(targets[0].labels, (None, True))
        self.assertEqual(targets[1].labels, (None, False))
        self.assertEqual(targets[0].text, "patient on warfarin")
        result = dispatch_metrics(targets, ((E[1],), (E[0], E[1])), E)
        self.assertEqual(result[E[0]]["unknown_selected"], 1)
        self.assertEqual(result[E[0]]["fp"], 0)
        self.assertEqual(result[E[1]]["tp"], 1)
        self.assertEqual(result[E[1]]["fp"], 1)
        self.assertEqual(result[E[1]]["routed_gold_frames"], 1)

    def test_blocked_context_stays_in_coverage_denominator(self):
        targets = project(b"one\ntwo", (Window(0, 3), Window(4, 7, False)),
                          (Fact(E[0], 0, 3, "one"), Fact(E[0], 4, 7, "two")), E, E)
        result = dispatch_metrics(targets, ((), (E[0],)), E)[E[0]]
        self.assertEqual(result, dict(tp=0, fp=0, fn=1, unknown_selected=0,
                                     blocked_selected=1, gold_frames=2,
                                     eligible_gold_frames=1, routed_gold_frames=0))
        self.assertEqual(targets[1].labels, (None, None))

    def test_multiple_facts_are_not_one_window_recall(self):
        targets = project(b"one two", (Window(0, 7),),
                          (Fact(E[0], 0, 3, "one"), Fact(E[0], 4, 7, "two")), E, ())
        result = dispatch_metrics(targets, ((E[0],),), E)[E[0]]
        self.assertEqual(result['tp'], 1)
        self.assertEqual(result['routed_gold_frames'], 2)
        self.assertEqual(project(b"one two", (), (), E, ()), ())
        self.assertEqual(dispatch_metrics((), (), E)[E[0]]['gold_frames'], 0)

    def test_bad_registries(self):
        for experts in ([], (), ("x", "x"), (1,), ("",), ("x" * 65,), tuple(map(str, range(33)))):
            with self.subTest(experts=experts), self.assertRaises(ValueError):
                project(b"abc", (), (), experts, ())

    def test_source_and_population_limits(self):
        for source in ("abc", b"", b"x" * 65537, b"\xff"):
            with self.subTest(source=str(source)[:20]), self.assertRaises(ValueError):
                project(source, (), (), E, ())
        for windows, facts, complete in (([], (), ()), ((Window(0, 1),) * 513, (), ()),
                                          ((), [], ()), ((), (None,) * 4097, ()),
                                          ((), (), []), ((), (), (E[0], E[0])),
                                          ((), (), ("unknown",))):
            with self.subTest(windows=str(windows)[:20]), self.assertRaises(ValueError):
                project(b"abc", windows, facts, E, complete)

    def test_window_bounds_and_utf8_boundaries(self):
        for window in (None, Window(0, 1, 1), Window(-1, 1), Window(0, 0),
                       Window(True, 1), Window(0, 9), Window(0, False), Window("0", 1)):
            with self.subTest(window=window), self.assertRaises(ValueError):
                project(b"abc", (window,), (), E, ())
        for window in (Window(1, 3), Window(0, 1)):
            with self.subTest(window=window), self.assertRaises(ValueError):
                project("感染".encode(), (window,), (), E, ())
        for windows, source in (((Window(0, 2), Window(1, 3)), b"abc"),
                                ((Window(0, 129),), b"a" * 129)):
            with self.assertRaises(ValueError):
                project(source, windows, (), E, ())
        self.assertEqual(project(b"a" * 129, (Window(0, 129, False),), (), E, E)[0].labels,
                         (None, None))

    def test_gold_quote_identity_and_assignment(self):
        one = Fact(E[0], 0, 3, "abc")
        for facts in ((None,), (Fact("unknown", 0, 3, "abc"),),
                      (Fact(E[0], 0, 3, "wrong"),), (Fact(E[0], 0, 3, b"abc"),),
                      (one, one), (Fact(E[0], 0, 9, "abc"),)):
            with self.subTest(facts=facts), self.assertRaises(ValueError):
                project(b"abc", (Window(0, 3),), facts, E, E)
        for windows in ((), (Window(0, 1), Window(1, 3))):
            with self.assertRaisesRegex(ValueError, "single containing window"):
                project(b"abc", windows, (one,), E, E)

    def test_dispatch_refuses_population_or_malformed_labels(self):
        target = Target("x", Window(0, 1), (True, None), (1, 0), E)
        for targets, predictions in (([], ()), ((), []), ((target,), ()),
                                      ((None,), ((),)), ((target,), ([],)),
                                      ((target,), (("unknown",),)),
                                      ((target,), ((E[0], E[0]),))):
            with self.subTest(predictions=predictions), self.assertRaises(ValueError):
                dispatch_metrics(targets, predictions, E)
        for bad in (Target("x", None, (True, None), (1, 0), E),
                    Target("x", Window(0, 1, 1), (True, None), (1, 0), E),
                    Target("x", Window(0, 1), [], (1, 0), E),
                    Target("x", Window(0, 1), (True, None), [], E),
                    Target("x", Window(0, 1), (True,), (1, 0), E),
                    Target("x", Window(0, 1), (True, None), (1,), E),
                    Target("x", Window(0, 1), (1, None), (1, 0), E),
                    Target("x", Window(0, 1), (True, None), (True, 0), E),
                    Target("x", Window(0, 1), (True, None), (-1, 0), E),
                    Target("x", Window(0, 1, False), (True, None), (1, 0), E),
                    Target("x", Window(0, 1), (False, None), (1, 0), E),
                    Target("x", Window(0, 1), (True, None), (0, 0), E)):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                dispatch_metrics((bad,), ((),), E)

    def test_registry_identity_is_ordered_and_not_just_length(self):
        target = project(b"abc", (Window(0, 3),),
                         (Fact(E[0], 0, 3, "abc"),), E, E)
        for registry in ((E[1], E[0]), ("other", E[1])):
            with self.subTest(registry=registry), self.assertRaises(ValueError):
                dispatch_metrics(target, ((),), registry)
        forged = Target("abc", Window(0, 3), (True, False), (1, 0), list(E))
        with self.assertRaises(ValueError):
            dispatch_metrics((forged,), ((),), E)
        self.assertEqual(target[0].experts, E)

    def test_per_note_budgets_and_type_checks_precede_sets(self):
        for complete in ((E[0],) * 3, ([],)):
            with self.assertRaises(ValueError):
                project(b"abc", (), (), E, complete)
        target = Target("abc", Window(0, 3), (True, None), (1, 0), E)
        for chosen in ((E[0],) * 3, ([],)):
            with self.assertRaises(ValueError):
                dispatch_metrics((target,), (chosen,), E)
        with self.assertRaises(ValueError):
            dispatch_metrics((target,) * 513, ((),) * 513, E)
        bad = Target("abc", Window(0, 3), (True, None), (4097, 0), E)
        with self.assertRaises(ValueError):
            dispatch_metrics((bad,), ((),), E)
        large = Target("abc", Window(0, 3), (True, None), (2049, 0), E)
        with self.assertRaises(ValueError):
            dispatch_metrics((large, large), ((), ()), E)


if __name__ == "__main__":
    unittest.main()
