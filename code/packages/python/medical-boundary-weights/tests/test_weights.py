import unittest

from medical_boundary_weights import HEADS, LossWeights, boundary_weights, head_losses, prepare


def labels():
    return {
        "bio": ((1, 2, 0, -1), (0, 0, -1, -1)),
        **{head: ((0, 0, -1, -1), (-1, -1, -1, -1)) for head in HEADS[1:]},
    }


class Controls(unittest.TestCase):
    def test_plan_preserves_all_seven_attribute_terms_and_opaque_consumer(self):
        p = prepare((b"ab;", b"xy"), labels(), 1)
        self.assertEqual(p.heads[0][1], ((8.0, 2.0, 2.0, 0.0), (1.0, 1.0, 0.0, 0.0)))
        for _, rows in p.heads[1:]:
            self.assertEqual(rows, ((1.0, 1.0, 0.0, 0.0), (0.0, 0.0, 0.0, 0.0)))
        calls = []

        def evaluate(head, weights):
            calls.append((head, weights))
            return object()

        out = head_losses(p, evaluate)
        self.assertEqual(tuple(head for head, _ in out), HEADS)
        self.assertEqual(len(calls), 8)
        self.assertEqual(boundary_weights(b"ab;", (1, 2, 0), 0)[0], (8.0, 1.0, 1.0))

    def test_UTF8_adjacent_end_and_padding(self):
        self.assertEqual(boundary_weights("é;".encode(), (1, 2, 0))[1], (1, 1, 1))
        self.assertEqual(boundary_weights(b"ab", (1, 1))[1], (1, 1))
        self.assertEqual(boundary_weights(b"ab", (1, 2, -1))[1], (0, 1, 0))
        self.assertEqual(boundary_weights(b"ab", (0, 0))[0], (1.0, 1.0))
        self.assertEqual(boundary_weights("é".encode(), (0, 0))[1], (0, 0))
        self.assertEqual(boundary_weights("aé".encode(), (1, 2, 2))[1], (0, 1, 1))

    def test_boundary_failures(self):
        invalid = [
            (b"", (), 1),
            (b"x", [1], 1),
            (b"x", (True,), 1),
            (b"x", (3,), 1),
            (b"x", (1, 0), 1),
            (b"x", (1,), float("nan")),
            (b"x", (1,), 9),
            (b"x", (1,), True),
            (b"x", (2,), 1),
            ("é".encode(), (1, 0), 1),
            (b"\xff", (1,), 1),
            (b"x" * 129, (0,) * 129, 1),
            (b"x", (0,) * 129, 1),
        ]
        for source, gold, alpha in invalid:
            with self.subTest(gold=gold), self.assertRaises((ValueError, UnicodeError)):
                boundary_weights(source, gold, alpha)

    def test_plan_failures(self):
        for size in (9, 4096):
            with self.assertRaisesRegex(ValueError, "exact label heads"):
                prepare((b"x",), {f"extra-{i}": () for i in range(size)})
        for sources, data in (
            ([], labels()),
            ((), labels()),
            ((b"x",), {}),
            ((b"x",), {**labels(), "bio": ()}),
        ):
            with self.assertRaises(ValueError):
                prepare(sources, data)
        for row in ([0, 0, -1, -1], (0,), (-1, 0, -1, -1), (4096, 0, -1, -1), (True, 0, -1, -1)):
            data = labels()
            data["kind"] = (row, (-1, -1, -1, -1))
            with self.assertRaises(ValueError):
                prepare((b"ab;", b"xy"), data)
        p = prepare((b"ab;", b"xy"), labels())
        for heads in (
            None,
            (),
            ((),) * 8,
            tuple((name, []) for name in HEADS),
            tuple((name, ((),)) for name in HEADS),
            tuple((name, ((float("nan"),),)) for name in HEADS),
            tuple((name, ((1.0,),) if name == "bio" else ((1.0, 1.0),)) for name in HEADS),
        ):
            with self.assertRaises(ValueError):
                LossWeights(heads)
        with self.assertRaises(ValueError):
            LossWeights(tuple((name, ((1.0,),) if name == "bio" else ((0.5,),)) for name in HEADS))
        for value, callback in ((None, lambda *a: 0), (p, None)):
            with self.assertRaises(ValueError):
                head_losses(value, callback)


if __name__ == "__main__":
    unittest.main()
