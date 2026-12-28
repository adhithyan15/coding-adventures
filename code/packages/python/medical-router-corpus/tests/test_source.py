"""Independent source controls: intentions never override finished evidence."""

import unittest
from dataclasses import replace

from medical_router_corpus import (
    Concept,
    catalog,
    fingerprint,
    negative_meaning,
    partition,
    positive_meaning,
    recover,
)

C = (
    Concept("mycin", "mycin_observation", "obs_fever_present", ("fever", "febrile")),
    Concept("medication_allergy", "medication", "warfarin", ("warfarin", "Coumadin")),
)


class SourceTests(unittest.TestCase):
    def test_positive_families_and_aliases(self):
        texts = [
            "patient now: reports fever. ~~ mother planned: asks about Coumadin?",
            "For patient, now: reports fever. || For mother, planned: asks about Coumadin?",
            "now; patient -> reports fever. // planned; mother -> asks about Coumadin?",
        ]
        means = []
        for text, family in zip(texts, ("train", "dev", "test"), strict=True):
            parsed = recover(text.encode(), C)
            self.assertEqual(parsed.family, family)
            self.assertEqual(parsed.complete, ("mycin", "medication_allergy"))
            self.assertEqual([i.expert for i in parsed.items], ["mycin", "medication_allergy"])
            self.assertEqual(parsed.items[1].kind, "query")
            self.assertEqual(parsed.items[1].time, "planned")
            self.assertEqual(parsed.items[1].subject, "mother")
            for item in parsed.items:
                self.assertEqual(text.encode()[item.start : item.end].decode(), item.quote)
            means.append(parsed.meaning)
        self.assertEqual(len(set(means)), 1)

    def test_state_recovery_is_not_generator_intention(self):
        denied = recover(b"father previously: denies fever.", C).items[0]
        self.assertEqual(
            (denied.polarity, denied.certainty, denied.time), ("denied", "certain", "historical")
        )
        possible = recover(b"patient now: possibly fever.", C).items[0]
        self.assertEqual((possible.kind, possible.certainty), ("uncertainty", "possible"))
        self.assertNotEqual(positive_meaning((denied,)), positive_meaning((possible,)))

    def test_nonascii_and_repeated_quote_offsets(self):
        text = "記録 patient now: reports fever. ~~ patient now: reports fever."
        result = recover(text.encode(), C)
        self.assertEqual(result.items[0].start, 0)
        self.assertEqual(
            result.items[1].start, len("記録 patient now: reports fever. ~~ ".encode())
        )
        self.assertNotEqual(result.items[0].start, result.items[1].start)
        self.assertNotEqual(result.meaning, positive_meaning((result.items[0],)))

    def test_metadata_is_nonasserted_and_grouped_by_concepts(self):
        texts = [
            'Export fields ["fever" & "warfarin"]; not a patient claim.',
            'Index labels: "Coumadin" / "febrile"; no patient assertion.',
            'Quoted schema terms "fever" + "warfarin" only; no clinical assertion.',
        ]
        results = [recover(t.encode(), C) for t in texts]
        self.assertTrue(all(not r.items for r in results))
        self.assertEqual(len({r.meaning for r in results}), 1)
        self.assertEqual(
            results[0].metadata_pair,
            (("medication", "warfarin"), ("mycin_observation", "obs_fever_present")),
        )
        for text in [
            'Index labels: "unknown" / "fever"; no patient assertion.',
            'Index labels: "fever" / "febrile"; no patient assertion.',
        ]:
            with self.assertRaises(ValueError):
                recover(text.encode(), C)

    def test_invalid_catalog(self):
        bad = [
            [],
            (),
            (None,),
            (C[0],) * 129,
            (C[0], C[0]),
            (replace(C[0], expert="unknown"),),
            (replace(C[0], predicate="medication"),),
            (replace(C[0], value=""),),
            (replace(C[0], value=1),),
            (replace(C[0], aliases=[]),),
            (replace(C[0], aliases=()),),
            (replace(C[0], aliases=("a",) * 33),),
        ]
        for alias in (1, "", "x" * 65, "a\nb", "a\rb", 'a"b', "a ~~ b", "a || b", "a // b"):
            bad.append((replace(C[0], aliases=(alias,)),))
        bad.append((C[0], replace(C[1], aliases=("FEVER",))))
        for entries in bad:
            with self.subTest(entries=str(entries)[:50]), self.assertRaises(ValueError):
                catalog(entries)
        self.assertEqual(
            catalog((replace(C[0], aliases=("fever", "FEVER")),))["fever"].value,
            "obs_fever_present",
        )

    def test_source_refuses_incomplete_or_unknown_gold(self):
        for source in (
            "patient now: reports fever.",
            b"",
            b"x" * 129,
            b"\xff",
            b"patient now: mystery fever.",
            b"patient now: reports unknown.",
            b"patient now: reports fever?",
            b"patient later: reports fever.",
            b"patient now: reports fever. ~~ patient now: reports fever. ~~ x",
            b"patient now: reports fever. ~~ unrelated text",
        ):
            with self.subTest(source=source), self.assertRaises(ValueError):
                recover(source, C)

    def test_meaning_and_partition_bounds(self):
        sample = recover(b"patient now: reports fever.", C).items[0]
        for items in (
            [],
            (),
            (sample,) * 3,
            (None,),
            (replace(sample, value=""),),
            (replace(sample, value="x" * 65),),
        ):
            with self.assertRaises(ValueError):
                positive_meaning(items)
        for pair in (
            [],
            (),
            (("x", "y"),),
            (("x", "y"),) * 2,
            (("x", 1), ("z", "v")),
            (("x", "y"), ("z", "x" * 65)),
        ):
            with self.assertRaises(ValueError):
                negative_meaning(pair)
        for raw in (None, "", "x" * 64, "0" * 63):
            with self.assertRaises(ValueError):
                partition(raw)
        self.assertEqual(
            {partition(f"{i:064x}") for i in (0, 1 << 224, 2 << 224)}, {"train", "dev", "test"}
        )
        self.assertEqual(fingerprint(" Fever  NOW "), fingerprint("fever now"))
        for text in (None, "", "x" * 65537, "界" * 30000):
            with self.assertRaises(ValueError):
                fingerprint(text)


if __name__ == "__main__":
    unittest.main()
