"""Analytic posterior controls are independent of the implementation's pooling."""

import unittest
from math import exp

from medical_reader_selection.confidence import HEADS, span_confidence


def fixture():
    outputs = {n: [[0.0, 2.0], [0.0, 2.0], [0.0, 2.0]] for n in HEADS}
    outputs["bio"] = [[0.0, 2.0, 0.0], [0.0, 0.0, 2.0], [2.0, 0.0, 0.0]]
    return outputs, {n: 1 for n in HEADS}


class ConfidenceTests(unittest.TestCase):
    def test_known_posterior_and_pooled_labels(self):
        outputs, labels = fixture()
        self.assertAlmostEqual(span_confidence(outputs, labels, 0, 2), exp(2) / (exp(2) + 2))
        outputs["value"] = [[0.0, 0.5], [0.0, 1.5], [0.0, 2.0]]
        self.assertAlmostEqual(span_confidence(outputs, labels, 0, 2), exp(1) / (exp(1) + 1))
        outputs["value"] = [[0.0, 0.0], [0.0, 0.0], [0.0, 0.0]]
        labels["value"] = 0
        self.assertEqual(span_confidence(outputs, labels, 0, 2), 0.5)
        labels["value"] = 1
        with self.assertRaisesRegex(ValueError, "argmax"):
            span_confidence(outputs, labels, 0, 2)

    def test_invalid_shapes_indices_and_nonfinite_values_fail(self):
        outputs, labels = fixture()
        for start, end in [(True, 2), (-1, 2), (0, 0), (0, 4)]:
            with self.assertRaises(ValueError):
                span_confidence(outputs, labels, start, end)
        for changed in [
            {},
            {**outputs, "extra": []},
            {**outputs, "bio": []},
            {**outputs, "bio": [[0.0, 1.0]] * 3},
            {**outputs, "bio": [[]] * 3},
            {**outputs, "kind": [[0.0, 1.0]]},
            {**outputs, "kind": [[float("nan"), 1.0]] * 3},
            {**outputs, "kind": [[True, 1.0]] * 3},
            {**outputs, "kind": [[10**1000, 1.0]] * 3},
            {**outputs, "kind": [[0.0, 1.0], [], [0.0, 1.0]]},
        ]:
            with self.assertRaises(ValueError):
                span_confidence(changed, labels, 0, 2)
        for changed in [{}, {**labels, "value": 2}, {**labels, "value": True}]:
            with self.assertRaises(ValueError):
                span_confidence(outputs, changed, 0, 2)
