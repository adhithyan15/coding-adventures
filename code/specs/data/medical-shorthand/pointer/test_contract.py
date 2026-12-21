"""Infrastructure fixtures only: these authored strings never enter training."""
import copy
import math
import unittest

import core
from . import clinical_specs as clinical
from . import contract as c
from . import dataset as d


def record(text="current CP", split=None):
    item = {"kind": "fact", "subject": "patient", "predicate": "symptom", "value": "chest_pain",
            "polarity": "affirmed", "certainty": "certain", "time": "current", "start": 0, "end": len(text.encode())}
    family = core.digest(core.canonical({k: item[k] for k in c.ATTRIBUTES}))
    return {"text": text, "items": [item], "split": split or d.family_split(family),
            "origins": [{"id": "fixture", "family": family}], "tier": "test_only"}


def outputs(row, vocabulary):
    size = len(row["text"].encode())
    result = {name: [[-12.0] * len(vocabulary[name]) for _ in range(size)] for name in c.ATTRIBUTES}
    result["bio"] = [[12.0, -12.0, -12.0] for _ in range(size)]
    for item in row["items"]:
        for i in range(item["start"], item["end"]):
            result["bio"][i] = [-12.0, 12.0 if i == item["start"] else -12.0,
                                -12.0 if i == item["start"] else 12.0]
            for name in c.ATTRIBUTES:
                result[name][i][vocabulary[name].index(item[name])] = 12.0
    return result


class ContractTests(unittest.TestCase):
    def test_unicode_and_repeated_quotes_are_original_byte_pointers(self):
        row = record("µ; CP; CP")
        row["items"][0].update(start=8, end=10)
        vocabulary = c.schema([row])
        prediction, withheld = c.decode(row["text"].encode(), outputs(row, vocabulary), vocabulary)
        self.assertFalse(withheld)
        item = core.validate(row["text"].encode(), prediction)["items"][0]
        self.assertEqual((item["span"]["start"], item["span"]["end"], item["occurrence"]), (8, 10, 1))

    def test_utf8_decoder_cannot_begin_on_continuation_byte(self):
        source = "µx".encode()
        spans = c.bio_spans(source, [[0, 8, 0], [0, 100, 0], [8, 0, 0]])
        for start, end in spans:
            source[:start].decode()
            source[start:end].decode()
            source[end:].decode()

    def test_invalid_semantic_tuple_is_withheld_and_remains_a_gap(self):
        row = record()
        extra = copy.deepcopy(row)
        extra["items"][0].update(kind="query", polarity="unknown", certainty="unknown")
        vocabulary = c.schema([row, extra])
        logits = outputs(row, vocabulary)
        for vector in logits["kind"]:
            vector[:] = [-12, 12]
        prediction, withheld = c.decode(row["text"].encode(), logits, vocabulary)
        self.assertEqual(prediction["items"], [])
        self.assertIn("query requires", withheld[0]["reason"])
        self.assertFalse(core.validate(row["text"].encode(), prediction)["complete"])

    def test_shape_and_nonfinite_outputs_are_rejected(self):
        row = record()
        vocabulary = c.schema([row])
        for value in ([], [[0, 1]], [[0, 1, math.nan]] * len(row["text"])):
            with self.assertRaises(core.Invalid):
                c.bio_spans(row["text"].encode(), value)
        logits = outputs(row, vocabulary)
        del logits["time"]
        with self.assertRaises(core.Invalid):
            c.decode(row["text"].encode(), logits, vocabulary)

    def test_threshold_does_not_convert_withheld_evidence_to_discard(self):
        row = record()
        vocabulary = c.schema([row])
        result, withheld = c.decode(row["text"].encode(), outputs(row, vocabulary), vocabulary, 1)
        self.assertTrue(withheld)
        self.assertFalse(result["discards"])
        with self.assertRaises(core.Invalid):
            c.decode(row["text"].encode(), outputs(row, vocabulary), vocabulary, 2)

    def test_schema_rejects_unknown_fields_duplicates_and_non_atoms(self):
        vocabulary = c.schema([record()])
        for change in ({"extra": ["a"]}, {"subject": ["patient", "patient"]},
                       {"value": ["not an atom"]}, {"kind": ["diagnosis"]}):
            with self.assertRaises(core.Invalid):
                c.check_schema({**vocabulary, **change})

    def test_overlaps_and_invalid_pointers_are_not_silently_dropped(self):
        row = record()
        row["items"].append(dict(row["items"][0]))
        with self.assertRaises(core.Invalid):
            c.checked_record(row)
        row = record()
        row["items"][0]["end"] += 1
        with self.assertRaises(core.Invalid):
            c.checked_record(row)

    def test_joint_metric_requires_semantics_as_well_as_pointers(self):
        row = record()
        vocabulary = c.schema([row])
        prediction, _ = c.decode(row["text"].encode(), outputs(row, vocabulary), vocabulary)
        self.assertEqual(c.scores(row["text"].encode(), row["items"], prediction)["correct"], 1)
        prediction["items"][0]["polarity"] = "denied"
        self.assertEqual(c.scores(row["text"].encode(), row["items"], prediction)["correct"], 0)


class DataTests(unittest.TestCase):
    def test_case_sensitive_units_are_preserved_by_default(self):
        row = record("mM MM mm")
        for index in range(20):
            self.assertEqual(d.compose([row], row["split"], index, 117)["text"], row["text"])

    def test_semantic_family_split_is_style_invariant(self):
        for i in range(128):
            a, b = clinical.specification(i, 117), clinical.specification(i + 128, 117)
            self.assertEqual((a["family"], a["split"]), (b["family"], b["split"]))
            self.assertNotEqual(a["style"], b["style"])

    def test_composition_is_deterministic_and_keeps_origins_and_byte_anchors(self):
        row = record("µ current CP")
        a = d.compose([row], row["split"], 4, 117)
        self.assertEqual(a, d.compose([row], row["split"], 4, 117))
        c.checked_record(a)
        self.assertEqual(a["origins"], row["origins"])

    def test_cross_split_origin_and_normalized_text_leaks_are_refused(self):
        row = record()
        other = copy.deepcopy(row)
        other["split"] = "dev" if row["split"] != "dev" else "test"
        with self.assertRaises(core.Invalid):
            d.check_isolation([row, other])
        other["origins"] = []
        with self.assertRaises(core.Invalid):
            d.check_isolation([row, other])

    def test_missing_split_and_oversized_clauses_fail_explicitly(self):
        row = record()
        with self.assertRaises(core.Invalid):
            d.compose([row], "invalid", 0, 117)
        with self.assertRaises(core.Invalid):
            d.compose([row], row["split"], 0, 117, 8)

    def test_lexical_screen_rejects_opposite_meanings(self):
        item = record()["items"][0]
        self.assertFalse(clinical.screen("Current CP", item))
        for phrase in ("Current no CP", "Current possible CP", "Current CP?", "Mother current CP", "Past CP"):
            self.assertTrue(clinical.screen(phrase, item), phrase)

    def test_lexical_screen_preserves_unknown_query_polarity(self):
        item = {**record()["items"][0], "kind": "query", "polarity": "unknown", "certainty": "unknown"}
        self.assertFalse(clinical.screen("Current CP?", item))
        self.assertTrue(clinical.screen("Current CP", item))

    def test_historically_is_a_time_qualifier_not_a_current_finding(self):
        item = {**record()["items"][0], "time": "historical"}
        self.assertFalse(clinical.screen("Historically CP", item))
        item["time"] = "current"
        self.assertTrue(clinical.screen("Historically CP", item))


if __name__ == "__main__":
    unittest.main()
