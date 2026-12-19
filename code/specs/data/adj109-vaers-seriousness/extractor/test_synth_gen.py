"""Tests for synth_gen.py: gold must be exact, or the data teaches lies.

Run from this directory: python3 -m unittest test_synth_gen
"""

from __future__ import annotations

import copy
import json
import os
import tempfile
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

    def test_uncertain_criterion_quotes_are_exact(self) -> None:
        # Pin the exact uncertain table: any edit to a cue, criterion
        # phrase, or tail must update this expectation deliberately, so a
        # trailing clause can never drift into a criterion span unnoticed.
        self.assertEqual(G._UNCERTAIN, {
            "death": [("may not", "survive the night", ""),
                      ("might", "die", ", the doctor said")],
            "life_threatening": [("may be developing", "a life-threatening reaction", ""),
                                 ("might", "stop breathing", ", we were warned")],
            "hospitalised": [("may need to be", "admitted to the hospital", ""),
                             ("might need", "hospital care overnight", "")],
            "hospital_prolonged": [("may have to", "stay in hospital longer", ""),
                                   ("might need", "a longer hospital stay", "")],
            "disability": [("may", "lose some use of that arm", ""),
                           ("might", "never walk the same again", "")],
            "congenital_anomaly": [("may have", "a heart defect", ", tests are pending"),
                                   ("may have", "a congenital anomaly", "")],
        })

    def test_invalid_attribute_values_are_caught(self) -> None:
        rec = next(r for r in G.generate(12, 40) if r["inferences"])
        for field, value in (("polarity", "maybe-ish"), ("subject", "alien"),
                             ("timing", "someday")):
            bad = copy.deepcopy(rec)
            bad["inferences"][0][field] = value
            self.assertTrue(G.validate_record(bad), field)

    def test_empty_cue_list_and_overlapping_cue_are_caught(self) -> None:
        rec = next(r for r in G.generate(13, 200)
                   if any(i["polarity"] == "negated" for i in r["inferences"]))
        bad = copy.deepcopy(rec)
        inf = next(i for i in bad["inferences"] if i["polarity"] == "negated")
        inf["cue_spans"]["polarity"] = []
        self.assertTrue(G.validate_record(bad))
        bad2 = copy.deepcopy(rec)
        inf2 = next(i for i in bad2["inferences"] if i["polarity"] == "negated")
        inf2["cue_spans"]["polarity"] = [dict(inf2["criterion_span"])]
        self.assertTrue(any("overlap" in p for p in G.validate_record(bad2)))

    def test_check_file_catches_disk_corruption_and_refuses_bad_out(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            out = os.path.join(td, "synth.jsonl")
            self.assertEqual(G.main(["--seed", "2", "--count", "30", "--out", out]), 0)
            self.assertEqual(G.main(["--check-file", out]), 0)
            # No silent overwrite.
            self.assertEqual(G.main(["--seed", "2", "--count", "30", "--out", out]), 2)
            # Symlink target must not be followed.
            link = os.path.join(td, "link.jsonl")
            os.symlink(out, link)
            before = open(out, encoding="utf-8").read()
            self.assertEqual(G.main(["--seed", "3", "--count", "5", "--out", link, "--force"]), 2)
            self.assertEqual(open(out, encoding="utf-8").read(), before)
            # Corrupt one span on disk: --check-file must fail.
            lines = open(out, encoding="utf-8").readlines()
            idx = next(n for n, line in enumerate(lines)
                       if json.loads(line)["inferences"])
            rec = json.loads(lines[idx])
            rec["inferences"][0]["criterion_span"]["span"][0] += 1
            lines[idx] = json.dumps(rec) + "\n"
            bad = os.path.join(td, "bad.jsonl")
            open(bad, "w", encoding="utf-8").writelines(lines)
            self.assertEqual(G.main(["--check-file", bad]), 1)

    def test_count_bounds(self) -> None:
        self.assertEqual(G.main(["--count", "0"]), 2)
        self.assertEqual(G.main(["--count", "-5"]), 2)

    def test_malformed_disk_records_fail_cleanly(self) -> None:
        good = G.generate(14, 5)
        lines = [json.dumps(r) for r in good]
        variants = [
            "{}", "[]", '"text"', '{"text": 3, "inferences": []}',
            '{"text": "x", "inferences": [3]}',
            '{"text": "x", "inferences": [{"kind": "death"}]}',
            '{"text": "x", "inferences": [], "seed": "NaN"}',
        ]
        for bad in variants:
            problems = G.check_jsonl(lines[:1] + [bad])
            self.assertTrue(problems, bad)

    def test_empty_and_duplicated_files_fail(self) -> None:
        self.assertTrue(G.check_jsonl([]))
        lines = [json.dumps(r) for r in G.generate(16, 10)]
        self.assertTrue(G.check_jsonl(lines + lines[:1]))       # duplicate
        self.assertTrue(G.check_jsonl(lines[:5] + lines[6:]))   # mid drop
        self.assertEqual(G.check_jsonl(lines), [])

    def test_deeply_nested_json_fails_cleanly(self) -> None:
        problems = G.check_jsonl(["[" * 2000 + "]" * 2000])
        self.assertTrue(problems)

    def test_check_file_rejects_relabelled_record(self) -> None:
        rec = next(r for r in G.generate(15, 60) if r["inferences"])
        bad = copy.deepcopy(rec)
        kinds = [k for k in G.KINDS if k != bad["inferences"][0]["kind"]]
        bad["inferences"][0]["kind"] = kinds[0]
        problems = G.check_jsonl([json.dumps(bad)])
        self.assertTrue(any("regenerate" in p for p in problems))


if __name__ == "__main__":
    unittest.main()
