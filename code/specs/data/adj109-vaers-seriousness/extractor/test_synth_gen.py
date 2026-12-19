"""Tests for synth_gen.py: gold must be exact, or the data teaches lies.

Run from this directory: python3 -m unittest test_synth_gen
"""

from __future__ import annotations

import copy
import unittest

import synth_gen as G


class SynthGenTests(unittest.TestCase):
    def test_generated_records_validate(self) -> None:
        records = G.generate(seed=3, count=120)
        self.assertEqual(G.check_records(records, seed=3, count=120), [])

    def test_same_seed_is_byte_identical(self) -> None:
        self.assertEqual(G.generate(9, 25), G.generate(9, 25))
        self.assertNotEqual(G.generate(9, 25), G.generate(10, 25))

    def test_every_span_slices_to_its_quote(self) -> None:
        for rec in G.generate(seed=4, count=80):
            raw = rec["text"].encode("utf-8")
            for inf in rec["inferences"]:
                lo, hi = inf["criterion_span"]["span"]
                self.assertEqual(raw[lo:hi].decode("utf-8"),
                                 inf["criterion_span"]["quote"])
                for items in inf["cue_spans"].values():
                    for item in items:
                        lo, hi = item["span"]
                        self.assertEqual(raw[lo:hi].decode("utf-8"), item["quote"])

    def test_shifted_span_is_caught(self) -> None:
        rec = next(r for r in G.generate(5, 40) if r["inferences"])
        bad = copy.deepcopy(rec)
        bad["inferences"][0]["criterion_span"]["span"][0] += 1
        self.assertTrue(G.validate_record(bad))

    def test_missing_polarity_cue_is_caught(self) -> None:
        rec = next(r for r in G.generate(6, 200)
                   if any(i["polarity"] == "negated" for i in r["inferences"]))
        bad = copy.deepcopy(rec)
        for inf in bad["inferences"]:
            inf["cue_spans"].pop("polarity", None)
        self.assertTrue(any("polarity cue" in p for p in G.validate_record(bad)))

    def test_unicode_parts_keep_byte_offsets(self) -> None:
        s = G.Sentence()
        s.add("l'enfant — très fatigué — ", "plain")
        s.add("était hospitalisé", "criterion")
        text, spans = s.render(byte_cursor=10)
        item = spans["criterion"][0]
        raw = ("0123456789" + text).encode("utf-8")
        self.assertEqual(raw[item["span"][0]:item["span"][1]].decode("utf-8"),
                         "était hospitalisé")

    def test_distractor_only_records_have_no_inferences_from_words(self) -> None:
        # A record whose recipe has no criterion block must carry no
        # inference, even when a distractor mentions criterion words.
        for rec in G.generate(seed=8, count=200):
            if not any(name.startswith("criterion:") for name in rec["recipe"]):
                self.assertEqual(rec["inferences"], [])

    def test_all_kinds_appear_at_scale(self) -> None:
        kinds = {i["kind"] for r in G.generate(11, 400) for i in r["inferences"]}
        self.assertEqual(kinds, set(G.KINDS))


if __name__ == "__main__":
    unittest.main()
