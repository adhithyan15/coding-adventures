"""Run invented fixtures through the explicitly selected native CLI."""

import json
import os
import unittest
from copy import deepcopy
from importlib.resources import files

from fixture_wire import Wire, claim_result

from dense_wire_proof import run
from examples.bounded_cli import bounded_cli

CLI = os.environ.get("DENSE_WIRE_ADJ_CLI")
RULES = files("dense_wire_proof").joinpath("dense-rules.adj").read_text(encoding="utf-8")


@unittest.skipUnless(CLI, "Set DENSE_WIRE_ADJ_CLI to a pinned executable for native tests")
class NativeDenseTests(unittest.TestCase):
    def execute(self, payload):
        return run(payload, native_executable=CLI, execute=bounded_cli, rules=RULES)

    def test_exact_identity_scope_duplicate_sites_and_cross_owner_conjunction(self):
        w = Wire(display="Ω résumé · visual only")
        report = w.frame(
            "!", [("sw", "+", "café note"), ("uw", "+", "left π—one"), ("kw", "?", "mémo ?")]
        )
        repeated = w.frame("!", [("sw", "+", "same signal ☀"), ("gl", "-", "native β / estimate")])
        wrong_case = w.frame("!", [("sw", "-", "case mismatch")], subject="éla")
        wrong_norm = w.frame("!", [("sw", "-", "decomposed")], subject="E\u0301la")
        wrong_visit = w.frame("!", [("sw", "-", "another visit")], encounter="run-7")
        reference = w.frame("~", [("sw", "-", "reference")])
        question = w.frame("#", [("gl", "+", "query")])
        gold = (
            (report[0], "symptom", "sweating", "present"),
            (report[1], "neuro", "unilateral_weakness", "present"),
            (report[2], "timeline", "last_known_well", "uncertain"),
            (repeated[0], "symptom", "sweating", "present"),
            (repeated[1], "measurement", "glucose", "not_low"),
        )
        for p in gold:
            w.predict(*p)
        for c, o, f, v in (
            (wrong_case[0], "symptom", "sweating", "absent"),
            (wrong_norm[0], "symptom", "sweating", "absent"),
            (wrong_visit[0], "symptom", "sweating", "absent"),
            (reference[0], "symptom", "sweating", "absent"),
            (question[0], "measurement", "glucose", "low"),
        ):
            w.predict(c, o, f, v)
        out = self.execute(w.payload(final_lf=True))
        self.assertEqual(claim_result(out), {(o, f, v, tuple(c["span"])) for c, o, f, v in gold})
        self.assertEqual(
            out["structural_owner_pages"], ["symptom", "neuro", "measurement", "timeline"]
        )
        self.assertEqual(
            [f["exclusions"] for f in out["source_status"]],
            [
                [],
                [],
                ["other_subject"],
                ["other_subject"],
                ["other_encounter"],
                ["reference"],
                ["question"],
            ],
        )
        self.assertEqual(len(out["conjunctions"]), 9)
        self.assertEqual([x["span"] for x in out["uncertainty"]], [report[2]["span"]])
        self.assertEqual(out["conflicts"], [])
        self.assertTrue(
            all(
                x["literal"] == w.raw[slice(*x["literal_span"])].decode() for x in out["assertions"]
            )
        )
        self.assertEqual(len(out["assertion_bindings"]), 5)
        proof = out["native_receipt"]
        self.assertEqual(len(proof["recall"][1]["answers"]), 5)

    def test_structural_conflict_blocks_predicted_state_even_without_contrary_prediction(self):
        w = Wire()
        first = w.frame(
            "!", [("sw", "+", "one report"), ("sw", "+", "second report"), ("gl", "+", "plain α")]
        )
        opposed = w.frame(
            "!", [("sw", "-", "unpredicted contrary witness"), ("kw", "?", "not resolved")]
        )
        w.frame("~", [("gl", "-", "reference only")])
        w.frame("!", [("gl", "-", "unrelated source")], subject="Another")
        w.predict(first[0], "symptom", "sweating", "present")
        w.predict(first[1], "symptom", "sweating", "present")
        w.predict(first[2], "measurement", "glucose", "low")
        out = self.execute(w.payload())
        self.assertEqual(
            claim_result(out), {("measurement", "glucose", "low", tuple(first[2]["span"]))}
        )
        self.assertEqual(len(out["conflicts"]), 2)
        self.assertEqual(
            {tuple(x["left"]["cell_span"]) for x in out["conflicts"]}, {tuple(opposed[0]["span"])}
        )
        self.assertEqual(
            [x["reasons"] for x in out["rejected_predictions"]],
            [["field_conflict"], ["field_conflict"]],
        )
        self.assertEqual(out["uncertainty"], [])
        self.assertIn(opposed[1]["span"], [x["span"] for x in out["structural_eligible"]])

    def test_explicit_uncertainty_can_conflict_with_a_definite_wire_state(self):
        w = Wire()
        a, b = w.frame("!", [("ec", "?", "uncertain report"), ("ec", "+", "definite report")])
        w.predict(a, "measurement", "ecg", "uncertain")
        out = self.execute(w.payload())
        self.assertEqual(out["assertions"], [])
        self.assertEqual(out["uncertainty"], [])
        self.assertEqual(
            out["conflicts"],
            [
                {
                    "field": "ecg",
                    "left": {"cell_span": b["span"], "value": "concerning"},
                    "right": {"cell_span": a["span"], "value": "uncertain"},
                }
            ],
        )

    def test_model_ownership_label_and_site_agreement(self):
        w = Wire()
        a, b, c = w.frame(
            "!", [("uw", "+", "ability"), ("cp", "-", "denied"), ("ec", "+", "read text")]
        )
        w.predict(a, "symptom", "unilateral_weakness", "present")
        w.predict(b, "symptom", "dyspnea", "absent")
        w.predict(c, "measurement", "ecg", "nonconcerning")
        w.predict({"span": c["field_span"]}, "measurement", "ecg", "concerning")
        out = self.execute(w.payload())
        self.assertEqual(out["assertions"], [])
        self.assertEqual(len(out["structural_eligible"]), 3)
        self.assertCountEqual(
            [x["reasons"] for x in out["rejected_predictions"]],
            [["wire_disagreement"]] * 3 + [["not_a_cell_site"]],
        )
        self.assertEqual(out["structural_owner_pages"], ["symptom", "neuro", "measurement"])

    def test_missing_predictions_and_empty_frame_supply_no_evidence(self):
        w = Wire()
        w.frame("!", [])
        w.frame("!", [("so", "+", "marked"), ("ec", "-", "reported")])
        out = self.execute(w.payload())
        self.assertEqual(len(out["structural_eligible"]), 2)
        self.assertEqual(out["canonical_program"], [])
        self.assertEqual(out["conjunctions"], [])
        blank = self.execute(Wire().payload(final_lf=True))
        self.assertEqual(blank["canonical_program"], [])
        self.assertEqual(blank["source_status"], [])

    def test_exact_replay_ignores_input_order_and_duplicate_model_proposal(self):
        w = Wire()
        a, b = w.frame("!", [("gl", "+", "read low"), ("ec", "-", "clear")])
        (c,) = w.frame("!", [("sc", "?", "unknown")])
        w.predict(a, "measurement", "glucose", "low")
        w.predict(b, "measurement", "ecg", "nonconcerning")
        w.predict(c, "neuro", "speech_change", "uncertain")
        normal = w.payload()
        reversed_payload = deepcopy(normal)
        reversed_payload["frames"].reverse()
        reversed_payload["frames"][1]["cells"].reverse()
        reversed_payload["predictions"].reverse()
        reversed_payload["predictions"].append(reversed_payload["predictions"][0])
        one, two = self.execute(normal), self.execute(reversed_payload)
        self.assertEqual(one, two)
        self.assertEqual(len(one["canonical_program"]), 3)
        self.assertEqual(len(one["conjunctions"]), 2)

    def test_native_diagnostics_require_complete_typed_bindings(self):
        w = Wire()
        w.frame("!", [("sw", "+", "one"), ("sw", "-", "two")])
        w.frame("#", [("ec", "?", "open")])
        genuine = self.execute(w.payload())["native_receipt"]

        for name, detail, invalid, error in (
            ("conflicting_sites", "Y", "uncertain", "conflicting_sites binding"),
            ("excluded_source", "Reason", "other_encounter", "excluded_source binding"),
            ("conflicting_sites", None, None, "unexpected number of bindings"),
        ):
            with self.subTest(error=error), self.assertRaisesRegex(ValueError, error):
                revised = deepcopy(genuine)
                query = next(q for q in revised["recall"] if q["query"].startswith(name + "("))
                if detail is None:
                    query["answers"].clear()
                else:
                    query["answers"][0]["bindings"][detail] = invalid
                run(
                    w.payload(),
                    native_executable=CLI,
                    execute=lambda *_: json.dumps(revised).encode("utf-8"),
                    rules=RULES,
                )

    def test_omitted_cells_and_frames_fail_closed(self):
        w = Wire()
        w.frame("!", [("sw", "+", "reported"), ("sw", "-", "conflicting")])
        w.frame("~", [("so", "+", "foil")])
        payload = w.payload()
        partial = deepcopy(payload)
        partial["frames"][0]["cells"].pop()
        with self.assertRaisesRegex(ValueError, "omitted"):
            self.execute(partial)
        partial = deepcopy(payload)
        partial["frames"].pop()
        with self.assertRaisesRegex(ValueError, "every original frame"):
            self.execute(partial)

    def test_invalid_state_geometry_and_literal_fail_closed(self):
        w = Wire()
        cells = w.frame("!", [("sw", "+", "Élan")])
        payload = w.payload()
        invalid = deepcopy(payload)
        invalid["frames"][0]["cells"][0]["state_span"] = cells[0]["field_span"]
        with self.assertRaisesRegex(ValueError, "consecutive"):
            self.execute(invalid)
        invalid = deepcopy(payload)
        invalid["frames"][0]["cells"][0]["literal_span"][0] += 1
        with self.assertRaises(UnicodeDecodeError):
            self.execute(invalid)
        w = Wire()
        w.frame("!", [("sw", "+", "reserved|delimiter")])
        with self.assertRaisesRegex(ValueError, "reserved"):
            self.execute(w.payload())

    def test_declared_identity_and_literal_byte_limits(self):
        w = Wire(subject="é" * 8, display="é" * 24)
        (a,) = w.frame("!", [("sw", "+", "é" * 36)])
        w.predict(a, "symptom", "sweating", "present")
        self.assertEqual(len(self.execute(w.payload())["assertions"]), 1)
        w = Wire(subject="é" * 9)
        with self.assertRaisesRegex(ValueError, "identity"):
            self.execute(w.payload())
        w = Wire()
        w.frame("!", [("sw", "+", "é" * 37)])
        with self.assertRaisesRegex(ValueError, "overlong"):
            self.execute(w.payload())


if __name__ == "__main__":
    unittest.main()
