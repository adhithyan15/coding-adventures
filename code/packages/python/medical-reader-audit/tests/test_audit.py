"""Small owned collaborators test reporting, not medical correctness."""

import copy
import unittest
from hashlib import sha256

from medical_reader_audit import ATTRIBUTES, audit_note


class Services:
    def __init__(self, *, predicted=True, wrong_score=False, grounded_subject=None):
        self.predicted = predicted
        self.wrong_score = wrong_score
        self.grounded_subject = grounded_subject

    def checked(self, row):
        assert isinstance(row["text"], str) and isinstance(row["items"], list)

    def decode(self, source, outputs, vocabulary, threshold):
        assert 0 <= threshold <= 1
        items = []
        if self.predicted:
            items.append(
                {
                    **{k: vocabulary[k][0] for k in ATTRIBUTES},
                    "quote": source.decode(),
                    "occurrence": 0,
                }
            )
        return {"items": items, "discards": []}, []

    def validate(self, source, raw):
        return {
            "items": [
                {
                    **i,
                    "span": {
                        "start": 0,
                        "end": len(source),
                        "quote": i["quote"],
                        "snapshot": sha256(source).hexdigest(),
                    },
                }
                for i in raw["items"]
            ]
        }

    def normalize(self, source, raw, table):
        result = copy.deepcopy(raw)
        if self.grounded_subject and result["items"]:
            result["items"][0]["subject"] = self.grounded_subject
        return result, {"clinical_validation": False}

    def scores(self, source, gold, raw):
        correct = sum(
            all(i[k] == g[k] for k in ATTRIBUTES) for i, g in zip(raw["items"], gold)
        )
        return {
            "gold": len(gold),
            "predicted": len(raw["items"]),
            "correct": correct + int(self.wrong_score),
            "exact": len(gold) == len(raw["items"]) == correct,
            "complete": True,
            "byte_valid": True,
        }

    def confidence(self, outputs, labels, start, end):
        return 0.9

    def arguments(self):
        return dict(
            checked_record=self.checked,
            decode=self.decode,
            validate=self.validate,
            normalize=self.normalize,
            score=self.scores,
            span_confidence=self.confidence,
        )


def fixture(text="a"):
    values = dict(
        kind="fact",
        subject="patient",
        predicate="medication",
        value="drug",
        polarity="affirmed",
        time="current",
        certainty="certain",
    )
    row = {
        "id": "source-1",
        "text": text,
        "items": [{**values, "start": 0, "end": len(text.encode())}],
    }
    vocabulary = {k: [v] for k, v in values.items()}
    outputs = {k: [[1.0] for _ in text.encode()] for k in ATTRIBUTES}
    outputs["bio"] = [[0.0, 10.0, 0.0] for _ in text.encode()]
    return row, outputs, vocabulary, {}


class AuditTests(unittest.TestCase):
    def test_exact_source_counts_and_confidence(self):
        result = audit_note(*fixture("é"), **Services().arguments())
        self.assertEqual(result["raw_score"]["correct"], 1)
        self.assertEqual(result["grounded_score"], result["raw_score"])
        self.assertEqual(result["accepted_confidence"][0]["span"]["end"], 2)
        self.assertEqual(
            result["diagnostics"]["accepted_confidence_coverage"],
            {"reported": 1, "raw_frames": 1},
        )

    def test_omissions_and_unconfigured_gold_are_never_dropped(self):
        row, outputs, vocabulary, table = fixture()
        row["items"][0]["value"] = "not_in_model"
        result = audit_note(row, outputs, vocabulary, table, **Services().arguments())
        self.assertEqual(result["raw_score"]["gold"], 1)
        self.assertEqual(result["raw_score"]["correct"], 0)
        self.assertEqual(
            result["diagnostics"]["gold_labels_absent_from_model"]["value"],
            ["not_in_model"],
        )
        self.assertEqual(
            result["diagnostics"]["attribute_errors_at_exact_boundaries"], {"value": 1}
        )
        result = audit_note(*fixture(), **Services(predicted=False).arguments())
        self.assertEqual(result["accepted_confidence"], [])
        self.assertEqual(len(result["diagnostics"]["missing_raw_joint_frames"]), 1)
        self.assertEqual(result["diagnostics"]["missing_gold_boundaries"], [(0, 1)])

    def test_grounding_and_scoring_cannot_hide_errors(self):
        for services in [
            Services(wrong_score=True),
            Services(grounded_subject="mother"),
        ]:
            with self.assertRaises(ValueError):
                audit_note(*fixture(), **services.arguments())

    def test_invalid_flags_exact_claims_and_quote_are_rejected(self):
        class BadFlag(Services):
            def scores(self, source, gold, raw):
                return {**super().scores(source, gold, raw), "byte_valid": 2}

        class WrongExact(Services):
            def scores(self, source, gold, raw):
                return {**super().scores(source, gold, raw), "exact": False}

        class WrongQuote(Services):
            def decode(self, source, outputs, vocabulary, threshold):
                raw, withheld = super().decode(source, outputs, vocabulary, threshold)
                raw["items"][0]["quote"] = "different"
                return raw, withheld

        for services in [BadFlag(), WrongExact(), WrongQuote()]:
            with self.assertRaises(ValueError):
                audit_note(*fixture(), **services.arguments())

    def test_invalid_head_census_and_duplicate_classes(self):
        row, outputs, vocabulary, table = fixture()
        for changed in [{}, {**outputs, "extra": []}]:
            with self.assertRaises(ValueError):
                audit_note(row, changed, vocabulary, table, **Services().arguments())
        vocabulary["value"] = ["drug", "drug"]
        with self.assertRaises(ValueError):
            audit_note(row, outputs, vocabulary, table, **Services().arguments())

    def test_bounded_finite_outputs_and_original_byte_population(self):
        for threshold in [True, -0.1, float("nan"), 1.1]:
            with self.assertRaises(ValueError):
                audit_note(*fixture(), threshold=threshold, **Services().arguments())
        for field, value in [
            ("bio", []),
            ("value", [[float("inf")]]),
            ("value", [[True]]),
            ("value", [[0.0, 1.0]]),
        ]:
            row, outputs, vocabulary, table = fixture()
            outputs[field] = value
            with self.assertRaises(ValueError):
                audit_note(row, outputs, vocabulary, table, **Services().arguments())
        with self.assertRaises(ValueError):
            audit_note(*fixture("x" * 129), **Services().arguments())
        row, outputs, vocabulary, table = fixture()
        vocabulary["value"] = 1
        with self.assertRaises(ValueError):
            audit_note(row, outputs, vocabulary, table, **Services().arguments())


if __name__ == "__main__":
    unittest.main()
