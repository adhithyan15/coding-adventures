"""Exercise final evidence without opening or predicting any real heldout."""

import unittest
from dataclasses import replace

from medical_reader_selection import Note
from medical_reader_selection.acceptance import (
    Audit,
    Resources,
    Ticket,
    _resources,
    audit_final_evidence,
)

HASH = "a" * 64
TICKET = Ticket(HASH, "b" * 64, "c" * 64, "d" * 64, "e" * 64, ("old:regression",))


def fixture():
    before = []
    for case in ["original", "lower", "upper", "mixed"]:
        for i in range(512):
            before.append(
                Note(
                    case + str(i), "p" + str(i), "fresh:" + case, 0 if case == "upper" else 1, 1, 1
                )
            )
        for i in range(128):
            before.append(Note(case + "n" + str(i), "n" + str(i), "fresh:" + case, 0, 0, 0))
    before.append(Note("old", "old", "old:regression", 1, 1, 1))
    after = [replace(n, correct=1) if n.stratum == "fresh:upper" and n.gold else n for n in before]
    grounded = [replace(n, correct=1) if n.gold else n for n in before]
    audits = tuple(Audit(n.identifier, True, True, True, True, True) for n in before)
    resources = Resources(
        HASH, HASH, 233875, 233875, 935500, 935500, 944596, (0.02,) * 240, (0.019,) * 240, 8, True
    )
    return before, after, grounded, grounded, audits, resources


def decide(values, ticket=TICKET, weights=HASH):
    return audit_final_evidence(ticket, weights, *values, resample=lambda n: tuple(range(n)))


class AcceptanceTests(unittest.TestCase):
    def test_raw_gain_and_grounded_diagnostics_are_separate(self):
        result = decide(fixture())
        self.assertTrue(result.eligible)
        self.assertTrue(
            all(v for k, v in result.diagnostics if k.startswith("diagnostic:grounded_positive"))
        )

    def test_identity_population_and_missing_old_strata_cannot_pass(self):
        v = fixture()
        self.assertFalse(decide(v, weights="f" * 64).eligible)
        self.assertFalse(
            decide(v, ticket=replace(TICKET, historical_strata=("old:missing",))).eligible
        )
        b, a, g, h, au, re = v
        # Removing the same note from all pipelines still violates the prospective census.
        small = (b[1:], a[1:], g[1:], h[1:], au[1:], re)
        self.assertFalse(decide(small).eligible)
        bad = [
            replace(n, group="another") if n.stratum == "fresh:mixed" and n.group == "p0" else n
            for n in b
        ]
        with self.assertRaises(ValueError):
            decide((bad, a, g, h, au, re))

    def test_citations_and_resource_evidence_are_conjunctive(self):
        v = fixture()
        b, a, g, h, au, re = v
        self.assertFalse(
            decide((b, a, g, h, (replace(au[0], raw_citations=False),) + au[1:], re)).eligible
        )
        for changed in [
            replace(re, candidate_architecture="f" * 64),
            replace(re, candidate_parameters=233876),
            replace(re, candidate_tensor_bytes=935504),
            replace(re, candidate_weight_bytes=32 * 1024 * 1024 + 1),
            replace(re, warmups=0),
            replace(re, original_requirements_verified=False),
        ]:
            self.assertFalse(all(value for _, value in _resources(changed)))
        damaged = [replace(n, correct=0) if n.identifier == "old" else n for n in h]
        self.assertFalse(
            dict(decide((b, a, g, damaged, au, re)).diagnostics)[
                "diagnostic:grounded_positive:old:regression"
            ]
        )

    def test_bad_tickets_audits_and_timing_fail_before_admission(self):
        v = fixture()
        b, a, g, h, au, re = v
        for changed in [
            replace(re, parent_seconds=(0.02,) * 239),
            replace(re, candidate_seconds=(True,) * 240),
            replace(re, candidate_seconds=(float("nan"),) * 240),
            replace(re, warmups=True),
            replace(re, parent_parameters=True),
            replace(re, parent_architecture="hash"),
        ]:
            with self.assertRaises(ValueError):
                decide((b, a, g, h, au, changed))
        for changed in [
            (),
            (replace(au[0], identifier="different"),) + au[1:],
            (replace(au[0], labels_checked=1),) + au[1:],
        ]:
            with self.assertRaises(ValueError):
                decide((b, a, g, h, changed, re))
        for hashes, strata in [("bad", ("old:regression",)), (HASH, ()), (HASH, ("fresh:upper",))]:
            with self.assertRaises(ValueError):
                Ticket(hashes, "b" * 64, "c" * 64, "d" * 64, "e" * 64, strata)
        with self.assertRaises(ValueError):
            decide(v, ticket=None)


class GroundedNegativeTests(unittest.TestCase):
    def test_negative_only_historical_stratum_is_not_a_missing_positive_population(self):
        b, a, g, h, au, re = fixture()
        extra = Note("negative-old", "negative-old", "old:negative", 0, 0, 0)
        ticket = replace(TICKET, historical_strata=("old:regression", "old:negative"))
        value = decide(
            (
                b + [extra],
                a + [extra],
                g + [extra],
                h + [extra],
                au + (Audit(extra.identifier, True, True, True, True, True),),
                re,
            ),
            ticket=ticket,
        )
        self.assertTrue(value.eligible)

    def test_grounded_negative_regression_is_diagnostic_and_parameter_budget_rejects(self):
        b, a, g, h, au, re = fixture()
        damaged = [
            replace(n, predicted=1) if n.identifier in ("uppern0", "uppern1") else n for n in h
        ]
        result = decide((b, a, g, damaged, au, re))
        self.assertFalse(dict(result.diagnostics)["diagnostic:grounded_negative:fresh:upper"])
        large = replace(re, parent_parameters=9 * 1024 * 1024, candidate_parameters=9 * 1024 * 1024)
        self.assertFalse(dict(_resources(large))["parameter_budget"])
        with self.assertRaises(ValueError):
            _resources(None)
        with self.assertRaises(ValueError):
            decide((b, a, g, h, au, re), weights="not-a-hash")


class DiagnosticPolicyTests(unittest.TestCase):
    def test_no_new_latency_gate_is_invented_after_training_began(self):
        b, a, g, h, au, re = fixture()
        result = decide((b, a, g, h, au, replace(re, candidate_seconds=(0.021,) * 240)))
        self.assertFalse(dict(result.diagnostics)["diagnostic:paired_p95_nonregression"])
        self.assertTrue(result.eligible)
        self.assertFalse(any(k.startswith("diagnostic:") for k, _ in result.gates))
        self.assertFalse(
            decide((b, a, g, h, au, replace(re, original_requirements_verified=False))).eligible
        )
