"""Positive-only losses may not hide behind fewer false positives on empty notes."""

import unittest
from dataclasses import replace

from test_loop import IDENTITY, MemoryJournal, NumericSession

from medical_training_loop import Plan, Policy, run
from medical_training_loop.poe import GATES, poe_development
from medical_training_loop.poe import DevelopmentNote as Note

PARENT = (
    Note("p1", 1, 1, 1, True, False),
    Note("p2", 1, 1, 1, True, False),
    *(Note("n" + str(i), 0, 0, 1, False, i < 4) for i in range(8)),
)
IMPROVED = tuple(replace(n, predicted=0, exact=True) if not n.gold else n for n in PARENT)


class PoEDevelopmentTests(unittest.TestCase):
    def test_aggregate_gain_positive_loss_is_rejected_by_actual_controller(self):
        damaged = (replace(IMPROVED[0], correct=0, predicted=0, exact=False),) + IMPROVED[1:]
        candidate = poe_development(PARENT, PARENT, damaged, IMPROVED, 0.0)
        gates = dict(candidate.gates)
        self.assertTrue(gates["old_all_f1"])
        self.assertFalse(gates["old_positive_f1"])
        self.assertTrue(gates["old_clinical_negative"])

        class ActualGateBackend(NumericSession):
            def development(self, thresholds):
                return tuple(
                    poe_development(PARENT, PARENT, damaged, IMPROVED, t) for t in thresholds
                )

        outcome = run(
            Plan(((0, 1),), 2),
            IDENTITY,
            Policy(1, (0.0, 0.3, 0.5, 0.7, 0.9), GATES),
            ActualGateBackend(),
            MemoryJournal(),
        )
        self.assertIsNone(outcome.best)
        self.assertEqual(outcome.status, "rejected_no_eligible_development")

    def test_retains_real_positive_and_all_negative_populations(self):
        c = poe_development(PARENT, PARENT, IMPROVED, IMPROVED, 0.5)
        self.assertTrue(all(v for _, v in c.gates))
        self.assertEqual(c.score, (1.0, 1.0, 1.0, 2.0))
        clinical_loss = tuple(
            replace(n, predicted=1, exact=False) if n.clinical_negative else n for n in IMPROVED
        )
        c = poe_development(IMPROVED, IMPROVED, IMPROVED, clinical_loss, 0.5)
        self.assertFalse(dict(c.gates)["fresh_clinical_negative"])
        for notes in [
            (Note("p", 1, 1, 1, True, False),),
            (Note("n", 0, 0, 0, True, False),),
            (Note("p", 1, 1, 1, True, False), Note("n", 0, 0, 0, True, False)),
        ]:
            c = poe_development(notes, notes, notes, notes, 0.0)
            self.assertFalse(all(v for _, v in c.gates))

    def test_population_identity_and_malformed_scores_fail(self):
        for notes in [(), [], (PARENT[0], PARENT[0]), ("score",)]:
            with self.assertRaises(ValueError):
                poe_development(notes, PARENT, PARENT, PARENT, 0.0)
        for changed in [
            PARENT[::-1],
            (replace(PARENT[0], identifier="changed"),) + PARENT[1:],
            (replace(PARENT[2], clinical_negative=False),) + PARENT[1:],
        ]:
            with self.assertRaises(ValueError):
                poe_development(PARENT, PARENT, changed, PARENT, 0.0)
        for threshold in [True, float("nan"), 2.0, "0"]:
            with self.assertRaises(ValueError):
                poe_development(PARENT, PARENT, PARENT, PARENT, threshold)
        for args in [
            ("", 1, 1, 1, True, False),
            ("x", True, 1, 1, True, False),
            ("x", 2, 1, 1, False, False),
            ("x", 0, 1, 1, True, False),
            ("x", 1, 1, 1, False, True),
            ("x", 1, 1, 1, 1, False),
        ]:
            with self.assertRaises(ValueError):
                Note(*args)
