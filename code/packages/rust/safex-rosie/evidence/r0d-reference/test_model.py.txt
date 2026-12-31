"""Owned values exercise semantics and admission without a foreign matcher."""

import itertools
import unittest
from dataclasses import replace

from model import Limits, Refusal, Work, expected, peg, regular, validate


def literal(text):
    return {"literal": text}


def sequence(*children):
    return {"sequence": list(children)}


def choice(*children):
    return {"choice": list(children)}


class ModelTests(unittest.TestCase):
    def test_commitment_counterexample_is_refused(self):
        tree = sequence(choice(literal("a"), literal("ab")), literal("c"))
        with self.assertRaisesRegex(Refusal, "unequal"):
            validate(tree)
        validate(tree, equal_width=False)
        self.assertIsNone(peg(tree, b"abc", 0, Work(100)))
        self.assertEqual(regular(tree, b"abc", 0, Work(100)), {3})
        with self.assertRaisesRegex(Refusal, "disagreement"):
            expected(tree, "abc", Work(100))

    def test_equal_width_matches_independent_finite_language(self):
        # The three words are authored separately from the two interpreters.
        tree = choice(
            sequence({"members": [97, 98]}, literal("a")),
            sequence(literal("a"), {"members": [97, 98]}),
        )
        self.assertEqual(validate(tree), 2)
        words = {"aa", "ab", "ba"}
        for length in range(4):
            for chars in itertools.product("ab\0é", repeat=length):
                text = "".join(chars)
                found = expected(tree, text, Work(10_000))
                starts = [i for i in range(len(text)) if text[i : i + 2] in words]
                span = None
                if starts:
                    i = starts[0]
                    start = len(text[:i].encode("utf8"))
                    span = [start, start + 2]
                self.assertEqual(found["search"], span)
                self.assertEqual(found["whole_text"] is not None, text in words)

    def test_unicode_byte_width_and_search_boundaries(self):
        tree = choice(literal("é"), literal("ab"))
        self.assertEqual(validate(tree), 2)
        self.assertEqual(expected(tree, "🙂abé", Work(100))["search"], [4, 6])
        with self.assertRaisesRegex(Refusal, "unequal"):
            validate(choice(literal("é"), literal("a")))

    def test_dropped_arm_and_wrong_membership_have_witnesses(self):
        tree = choice(literal("a"), {"members": [98, 99]})
        dropped = literal("a")
        wrong = choice(literal("a"), {"members": [98]})
        for other in (dropped, wrong):
            self.assertNotEqual(
                expected(tree, "c", Work(100)), expected(other, "c", Work(100))
            )

    def test_equal_width_reordering_is_not_a_span_witness(self):
        arms = [literal("a"), {"members": [97, 98]}]
        self.assertEqual(
            expected(choice(*arms), "a", Work(100)),
            expected(choice(*reversed(arms)), "a", Work(100)),
        )
        self.assertNotEqual(choice(*arms), choice(*reversed(arms)))

    def test_closed_schema(self):
        invalid = [
            None,
            [],
            {},
            {"literal": ""},
            {"literal": "a", "other": 1},
            {"literal": "\ud800"},
            {"members": []},
            {"members": [True]},
            {"members": [128]},
            {"members": [98, 97]},
            {"members": [97, 97]},
            {"sequence": []},
            {"choice": [literal("a")]},
            {"other": []},
        ]
        for tree in invalid:
            with self.subTest(tree=repr(tree)), self.assertRaises(Refusal):
                validate(tree)

    def test_exact_and_under_aggregate_limits(self):
        tree = sequence(
            choice(literal("a"), literal("b")), choice(literal("c"), literal("d"))
        )
        self.assertEqual(
            validate(tree, replace(Limits(), nodes=7, arm_edges=4, literal_bytes=4)), 2
        )
        for field, value in [
            ("nodes", 6),
            ("arm_edges", 3),
            ("literal_bytes", 3),
            ("per_choice", 1),
        ]:
            with self.subTest(field=field), self.assertRaises(Refusal):
                validate(tree, replace(Limits(), **{field: value}))
        members = sequence({"members": [97, 98]}, {"members": [98, 99]})
        validate(members, replace(Limits(), members=4))
        with self.assertRaises(Refusal):
            validate(members, replace(Limits(), members=3))

    def test_depth_and_cycles_are_bounded(self):
        tree = sequence(sequence(literal("a")))
        validate(tree, replace(Limits(), depth=3))
        with self.assertRaises(Refusal):
            validate(tree, replace(Limits(), depth=2))
        cycle = {"sequence": []}
        cycle["sequence"].append(cycle)
        with self.assertRaises(Refusal):
            validate(cycle)

    def test_exact_model_work_and_text_limits(self):
        # Two UTF-8 boundaries, two evaluators; each visits one node and byte.
        found = expected(literal("a"), "a", Work(8))
        self.assertEqual(found["whole_text"], [0, 1])
        with self.assertRaisesRegex(Refusal, "work"):
            expected(literal("a"), "a", Work(7))
        with self.assertRaisesRegex(Refusal, "text"):
            expected(literal("a"), "é", Work(100), replace(Limits(), text_bytes=1))

    def test_limits_cannot_be_enlarged_or_malformed(self):
        for field, value in [("nodes", 257), ("depth", -1), ("work", True)]:
            with self.subTest(field=field), self.assertRaises(Refusal):
                replace(Limits(), **{field: value})

    def test_malformed_and_oversized_text_is_a_typed_refusal(self):
        for text in (None, b"a", "\ud800", "a" * 4097):
            with self.subTest(text=repr(text)), self.assertRaises(Refusal):
                expected(literal("a"), text, Work(100))

    def test_unknown_frontend_is_not_an_implicit_fallback(self):
        from cases import build, source

        with self.assertRaisesRegex(Refusal, "unknown frontend"):
            build("unknown")
        with self.assertRaisesRegex(Refusal, "unknown frontend"):
            source(literal("a"), "unknown")

    def test_fixture_model_budgets_and_rendered_sources(self):
        from cases import build

        for frontend in ("pomsky", "rosie"):
            fixtures = build(frontend)
            self.assertEqual(fixtures["pattern_count"], 21)
            self.assertEqual(len({p["id"] for p in fixtures["patterns"]}), 21)
            for pattern in fixtures["patterns"]:
                self.assertLessEqual(pattern["model_work"], Limits().work)
                self.assertGreater(pattern["positive_byte_width"], 0)
            first = fixtures["patterns"][0]
            self.assertEqual(
                first["source"], '{"a" / "b"}' if frontend == "rosie" else '("a" | "b")'
            )


if __name__ == "__main__":
    unittest.main()
