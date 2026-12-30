"""Check the opt-in assertion layer without any model files."""

import unittest

from adj_er_research.assertion import adjust, proposals
from adj_er_research.assertion_stress import generate_stress


class AssertionTests(unittest.TestCase):
    def test_lexical_scope_and_polarity(self):
        for phrase in (
            "no evidence of sweating",
            "possible confusion",
            "family history: sweating",
            "visitor is confused",
            "sweatshirt in locker",
            "breathing normal",
        ):
            with self.subTest(phrase=phrase):
                raw = phrase.encode()
                self.assertEqual(adjust(raw, (0, len(raw)), None), [])

    def test_exact_subspan_and_symbolic_attribution(self):
        raw = "Triage → new confusion; dyspnea uncertain (today)".encode()
        predicted = adjust(raw, (0, len(raw)), None)
        self.assertEqual(
            [raw[slice(*f["span"])] for f in predicted],
            [b"new confusion", b"dyspnea uncertain"],
        )
        self.assertEqual([f["method"] for f in predicted], ["symbolic_assertion"] * 2)
        self.assertTrue(all("confidence" not in f for f in predicted))

    def test_existing_non_target_unchanged(self):
        raw = b"confusion absent"
        original = {"field": "confusion", "value": "absent", "span": [0, len(raw)]}
        self.assertEqual(adjust(raw, (0, len(raw)), original), [original])

    def test_synthetic_layouts_are_deterministic(self):
        records = list(generate_stress())
        self.assertEqual(records, list(generate_stress()))
        self.assertEqual(len({r["id"] for r in records}), 576)
        for row in records:
            raw = row["input"].encode()
            for f in row["facts"]:
                self.assertTrue(raw[slice(*f["span"])].decode().strip())
            for left, right in proposals(raw, (0, len(raw))):
                self.assertTrue(0 <= left < right <= len(raw))
