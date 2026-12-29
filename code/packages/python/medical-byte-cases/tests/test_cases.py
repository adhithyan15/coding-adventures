"""Byte and semantic counterexamples, independent of model predictions."""

import hashlib
import json
import unittest

from medical_byte_cases import Span, augment, negative_pair_key, partition, semantic_key, transform


def frame(**changes):
    return {
        "kind": "fact",
        "subject": "patient",
        "predicate": "medication",
        "value": "a",
        "polarity": "affirmed",
        "certainty": "certain",
        "time": "current",
        **changes,
    }


class CaseTests(unittest.TestCase):
    def test_all_ascii_and_non_ascii_byte_identity(self):
        raw = bytes(range(128))
        self.assertEqual(transform(raw, "original"), raw)
        self.assertEqual(transform(raw, "upper"), raw.upper())
        self.assertEqual(transform(raw, "lower"), raw.lower())
        mixed = transform(raw, "mixed")
        self.assertEqual(
            mixed,
            bytes(
                v.upper()[0] if i % 2 else v.lower()[0]
                for i, v in enumerate(bytes([b]) for b in raw)
            ),
        )
        source = "é — Mother and Ω NOW".encode()
        for mode in ("original", "upper", "lower", "mixed"):
            changed = transform(source, mode)
            self.assertEqual(len(source), len(changed))
            self.assertEqual([b for b in source if b >= 128], [b for b in changed if b >= 128])

    def test_repeated_quotes_keep_distinct_byte_occurrences(self):
        source = "é: fever; fever"
        start = len("é: ".encode())
        end = len(source.encode())
        example = augment(
            source, (Span(start, start + 5, "fever"), Span(end - 5, end, "fever")), "upper"
        )
        self.assertEqual(example.text, "é: FEVER; FEVER")
        self.assertEqual(tuple(s.quote for s in example.spans), ("FEVER", "FEVER"))
        self.assertEqual(example.spans[1].end, end)

    def test_input_and_offset_failures_never_truncate(self):
        for raw, mode, limit in (
            (b"", "upper", 128),
            (b"x" * 129, "upper", 128),
            (b"\xff", "lower", 128),
            (b"x", "padding", 128),
            (bytearray(b"x"), "upper", 128),
            (b"x", "upper", True),
            (b"x", "upper", 0),
            (b"x", "upper", 65537),
            (b"x", None, 128),
        ):
            with self.assertRaises(ValueError):
                transform(raw, mode, limit=limit)
        for text, spans in (
            ("é fever", (Span(1, 2, "x"),)),
            ("fever", (Span(0, 5, "wrong"),)),
            ("fever", (Span(-1, 5, "fever"),)),
            ("fever", (Span(0, 6, "fever"),)),
            ("fever", (Span(0, 0, ""),)),
            ("fever", (Span(True, 5, "ever"),)),
            ("fever", (Span(0, 5, "fever"), Span(0, 5, "fever"))),
            ("fever", ("not a span",)),
            ("fever", (Span(0, 5, 1),)),
            (None, ()),
            ("x", tuple(Span(0, 1, "x") for _ in range(129))),
        ):
            with self.assertRaises(ValueError):
                augment(text, spans, "upper")

    def test_keys_ignore_rendering_but_preserve_semantics_and_multiplicity(self):
        a, b = frame(), frame(value="b", subject="mother")
        key = semantic_key((a, b))
        self.assertEqual(key, semantic_key((b, {**a, "id": "different", "start": 27})))
        self.assertNotEqual(key, semantic_key((a, b, b)))
        self.assertNotEqual(key, semantic_key((a, frame(value="b", subject="patient"))))
        expected = hashlib.sha256(
            json.dumps(
                sorted(
                    tuple(
                        x[k]
                        for k in (
                            "kind",
                            "subject",
                            "predicate",
                            "value",
                            "polarity",
                            "certainty",
                            "time",
                        )
                    )
                    for x in (a, b)
                ),
                separators=(",", ":"),
            ).encode()
        ).hexdigest()
        self.assertEqual(key, expected)
        for items in (
            None,
            (),
            (frame(value=""),),
            (frame(value=1),),
            ({},),
            ("bad",),
            tuple(a for _ in range(129)),
            (frame(value="x" * 129),),
        ):
            with self.assertRaises(ValueError):
                semantic_key(items)

    def test_negative_groups_require_distinct_canonical_pairs(self):
        a, b = ("medication", "a"), ("allergy", "b")
        self.assertEqual(negative_pair_key((a, b)), negative_pair_key((b, a)))
        for pairs in (
            (a,),
            (a, a),
            (a, b, a),
            (a, ("", "b")),
            (a, (1, "b")),
            (a, "not a pair"),
            (a, ("x" * 129, "b")),
        ):
            with self.assertRaises(ValueError):
                negative_pair_key(pairs)

    def test_hash_partition_is_total_and_rejects_noncanonical_keys(self):
        for bucket in range(10):
            key = f"{bucket:08x}" + "0" * 56
            self.assertEqual(
                partition(key), "dev" if bucket == 0 else "test" if bucket == 1 else "train"
            )
        for key in ("", "A" * 64, "g" * 64, "0" * 63, None):
            with self.assertRaises(ValueError):
                partition(key)


if __name__ == "__main__":
    unittest.main()
