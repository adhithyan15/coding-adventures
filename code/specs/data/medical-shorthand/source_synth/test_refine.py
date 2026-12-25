"""Transformation invariants, independent of neural/clinical correctness."""
import copy
import unittest

import core
from .refine import refine, replay


def completion(quote, subject="patient", **extra):
    return {"items": [{"kind": "fact", "subject": subject, "predicate": "mycin_observation",
                       "value": "obs_fever_present", "polarity": "affirmed", "certainty": "certain",
                       "time": "current", "quote": quote, "occurrence": 0, **extra}], "discards": []}


class RefinementTests(unittest.TestCase):
    def test_exact_source_slice_and_unicode_global_offsets(self):
        source = "π; mom: fever".encode()
        first = completion("mom: fever")
        observed = []
        def infer(raw):
            observed.append(raw)
            return completion(raw.decode(), "mother"), []
        result, trace = refine(source, first, infer)
        self.assertEqual(observed, [b"mom: fever"])
        self.assertEqual(result["items"][0]["subject"], "mother")
        self.assertEqual(result["items"][0]["quote"], first["items"][0]["quote"])
        self.assertEqual(core.validate(source, result)["items"][0]["span"]["start"], 4)
        self.assertEqual(trace["model_calls"], 2)
        self.assertEqual(replay(source, first, trace), result)
        self.assertEqual(first["items"][0]["subject"], "patient")

    def test_fallback_preserves_frames_and_empty_first_pass(self):
        source, first = b"mom: fever", completion("mom: fever")
        partial = completion("fever", "mother")
        multiple = {"items": [completion("mom")["items"][0], partial["items"][0]], "discards": []}
        discarded = {**partial, "discards": [{"quote": "mom", "occurrence": 0, "reason": "test candidate"}]}
        for candidate in (partial, multiple, {"items": [], "discards": []}, discarded):
            result, trace = refine(source, first, lambda _: (candidate, []))
            self.assertEqual(result, first)
            self.assertEqual(len(trace["trials"]), 1)
        empty = {"items": [], "discards": []}
        result, trace = refine(source, empty, lambda _: self.fail("no frame should invoke a second pass"))
        self.assertEqual(result, empty)
        self.assertEqual(trace["model_calls"], 1)

    def test_trace_tampering_and_unbounded_context_are_rejected(self):
        source, first = b"mom: fever", completion("mom: fever")
        _, trace = refine(source, first, lambda raw: (completion(raw.decode(), "mother"), []))
        for change in ("count", "span", "format", "withheld", "keys"):
            bad = copy.deepcopy(trace)
            if change == "count":
                bad["model_calls"] = True
            elif change == "span":
                bad["trials"][0]["span"]["start"] = 1
            elif change == "format":
                bad["format"] = "other"
            elif change == "withheld":
                bad["trials"][0]["withheld"] = {}
            else:
                bad["trials"][0]["extra"] = 1
            with self.assertRaises(core.Invalid):
                replay(source, first, bad)
        with self.assertRaises(core.Invalid):
            refine(b"x" * 129, first, lambda _: ({}, []))
        overlapping = {"items": [first["items"][0], first["items"][0]], "discards": []}
        with self.assertRaises(core.Invalid):
            refine(source, overlapping, lambda _: ({}, []))
        with self.assertRaises(core.Invalid):
            refine(source, {**first, "discards": [{"quote": "mom", "occurrence": 0, "reason": "test"}]}, lambda _: ({}, []))


if __name__ == "__main__":
    unittest.main()
