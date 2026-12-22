"""CPU identity grounding tests, separate from neural or clinical accuracy."""
import copy
import unittest

import core
from .normalization import make_table, normalize, validate_table
from .test_data import catalog


def completion(text, *, predicate="medication", value="warfarin", kind="query", subject="patient", time="unspecified"):
    return {"items": [{"quote": text, "occurrence": 0, "kind": kind, "subject": subject,
                       "predicate": predicate, "value": value,
                       "polarity": "unknown" if kind == "query" else "denied",
                       "certainty": "unknown" if kind == "query" else "certain", "time": time}], "discards": []}


class NormalizationTests(unittest.TestCase):
    def setUp(self):
        self.table = make_table(catalog())

    def test_entity_grounding_preserves_spans_and_all_qualifiers(self):
        text = "mother prior denies taking MTX"
        raw = completion(text, predicate="allergy", kind="fact", subject="mother", time="historical")
        result, report = normalize(text.encode(), raw, self.table)
        item = result["items"][0]
        self.assertEqual((item["predicate"], item["value"]), ("medication", "methotrexate"))
        for key in ("quote", "occurrence", "kind", "subject", "time", "polarity", "certainty"):
            self.assertEqual(item[key], raw["items"][0][key])
        self.assertTrue(report["resolutions"][0]["changed"])
        self.assertEqual(raw["items"][0]["value"], "warfarin")

    def test_alias_evidence_uses_original_unicode_byte_offsets(self):
        text = "patient — Bactrim?"
        result, report = normalize(text.encode(), completion(text), self.table)
        self.assertEqual(result["items"][0]["value"], "trimethoprim_sulfamethoxazole")
        evidence = report["resolutions"][0]["alias_evidence"][0]
        self.assertEqual(text.encode()[evidence["start"]:evidence["end"]].decode(), "Bactrim")
        self.assertEqual(evidence["snapshot"], core.digest(text.encode()))

    def test_longer_explicit_phrase_dominates_nested_alias(self):
        text = "amox allergy?"
        raw = completion(text, predicate="allergy")
        result, report = normalize(text.encode(), raw, self.table)
        self.assertEqual(result["items"][0]["value"], "amoxicillin")
        self.assertEqual(report["resolutions"][0]["alias_evidence"][0]["quote"], "amox allergy")

    def test_unknown_multiple_and_ambiguous_relations_are_left_uncovered(self):
        for text, predicate in (("Bactrimish?", "medication"), ("MTX and Bactrim?", "medication"),
                                ("amox?", "symptom")):
            raw = completion(text, predicate=predicate)
            result, report = normalize(text.encode(), raw, self.table)
            self.assertEqual(result["items"], [])
            self.assertEqual(len(report["withheld"]), 1)
            self.assertFalse(core.validate(text.encode(), result)["complete"])

    def test_equal_literal_ambiguity_is_not_resolved_by_reference_or_order(self):
        table = {"version": 1, "status": "assistant_draft_unreviewed", "algorithm": "literal_alias_v1",
                 "entries": [{"alias": "RA", "value": "candidate_a"}, {"alias": "RA", "value": "candidate_b"}],
                 "types": {"candidate_a": ["condition"], "candidate_b": ["condition"]}}
        result, report = normalize(b"RA?", completion("RA?"), table)
        self.assertFalse(result["items"])
        self.assertIn("ambiguous", report["withheld"][0]["reason"])

    def test_alias_asset_update_can_ground_same_saved_raw_output_without_weights(self):
        raw = completion("ExampleDrug?")
        first, _ = normalize(b"ExampleDrug?", raw, self.table)
        self.assertFalse(first["items"])
        updated = copy.deepcopy(self.table)
        updated["entries"].append({"alias": "ExampleDrug", "value": "fictional_test_drug"})
        updated["types"]["fictional_test_drug"] = ["medication"]
        second, report = normalize(b"ExampleDrug?", raw, updated)
        self.assertEqual(second["items"][0]["value"], "fictional_test_drug")
        self.assertEqual(report["table_sha256"], core.digest(core.canonical(updated)))
        self.assertEqual(raw["items"][0]["value"], "warfarin")

    def test_bounds_provenance_overlap_and_discards_are_rejected(self):
        for change in ("status", "duplicate", "types", "count"):
            altered = copy.deepcopy(self.table)
            if change == "status":
                altered["status"] = "clinically_approved"
            elif change == "duplicate":
                altered["entries"].append(altered["entries"][0])
            elif change == "types":
                altered["types"]["adult"] = []
            else:
                altered["entries"] *= 100
            with self.assertRaises(core.Invalid):
                validate_table(altered)
        with self.assertRaises(core.Invalid):
            normalize(b"x" * 2049, completion("x" * 2049), self.table)
        raw = completion("MTX?")
        raw["items"].append(dict(raw["items"][0]))
        with self.assertRaises(core.Invalid):
            normalize(b"MTX?", raw, self.table)
        with self.assertRaises(core.Invalid):
            normalize(b"MTX?", {"items": [], "discards": [{"quote": "MTX?", "occurrence": 0, "reason": "test"}]}, self.table)


if __name__ == "__main__":
    unittest.main()
