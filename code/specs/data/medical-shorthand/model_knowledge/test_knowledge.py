"""Engineering tests. None of these assertions are clinician adjudication."""
import copy
import json
import tempfile
import unittest
from pathlib import Path

import core
from runtime import Native
from pointer import assets, rulebook
from . import build

HERE = Path(__file__).parent


class KnowledgeTests(unittest.TestCase):
    def setUp(self):
        self.raw = (HERE / "draft.jsonl").read_bytes()
        self.cards = build.cards(self.raw)
        self.groups = build.compile_groups(self.raw)

    def test_saved_model_cards_and_programs_keep_inferred_origin(self):
        self.assertEqual(len(self.cards), 12)
        self.assertEqual({key: len(value["tests"]) for key, value in self.groups.items()}, {"interactions": 121, "precautions": 128})
        for group in self.groups.values():
            assets.validate_tests(group["spec"], group["tests"])
            program = rulebook.compile_spec(group["spec"], {"model_draft": self.raw})
            self.assertIn(b"@trust(inferred)", program)
            self.assertNotIn(b"@trust(authoritative)", program)
            self.assertIn(b"hypothetical_review_flag", program)

    def test_legacy_source_defaults_and_invalid_trust_are_explicit(self):
        spec = copy.deepcopy(self.groups["interactions"]["spec"])
        spec.pop("source_trust")
        self.assertIn(b"@trust(authoritative)", rulebook.compile_spec(spec, {"model_draft": self.raw}))
        for trust in ({"missing": "inferred"}, {"model_draft": "clinically_validated"}):
            spec["source_trust"] = trust
            with self.assertRaises(core.Invalid):
                rulebook.compile_spec(spec, {"model_draft": self.raw})

    def test_reader_schema_descends_into_array_items_without_mutating_base(self):
        from model import extraction_schema
        from .live import constrained_schema
        base = extraction_schema()
        before = core.canonical(base)
        schema = constrained_schema(base, self.groups["interactions"]["spec"]["vocabulary"])
        self.assertEqual(core.canonical(base), before)
        self.assertIn("enum", schema["properties"]["items"]["items"]["oneOf"][0]["properties"]["value"])
        with self.assertRaises(core.Invalid):
            constrained_schema({}, {})

    def test_query_controls_change_output_mode_without_asserting_administration(self):
        card = self.cards[0][0]
        case = next(c for c in build.controls(card) if c["name"].endswith("p1_question"))
        self.assertEqual(case["expected"][0]["predicate"], "hypothetical_review_flag")
        source, completion = assets.test_input(case["findings"])
        interpreted = core.validate(source, json.loads(completion))
        program = core.emit(interpreted)
        self.assertIn(b"asked(patient, medication, trimethoprim_sulfamethoxazole, planned)", program)
        self.assertNotIn(b"finding(patient, medication, trimethoprim_sulfamethoxazole, affirmed", program)

    def test_historical_allergy_is_explicit_and_mutation_removes_only_that_support(self):
        spec = self.groups["precautions"]["spec"]
        mutated = build.omit_historical_allergy(spec)
        self.assertLess(len(mutated["rules"]), len(spec["rules"]))
        self.assertEqual(len(spec["rules"]), 21)
        self.assertTrue(any(c["name"] == "r11_amox_allergy_historical" for c in self.groups["precautions"]["tests"]))
        with self.assertRaises(core.Invalid):
            build.omit_historical_allergy(self.groups["interactions"]["spec"])

    def test_card_validation_rejects_promoted_status_and_untyped_risks(self):
        for change in ({"source_status": "clinically_approved"}, {"drug": "invalid name"}, {"risks": []},
                       {"risks": [{"predicate": "condition", "value": "fixture", "times": ["planned"]}]}):
            row = {**self.cards[0][0], **change}
            with self.assertRaises(core.Invalid):
                build.cards(core.canonical(row))
        with self.assertRaises(core.Invalid):
            build.cards(self.raw + self.raw)


class NativeKnowledgeTests(unittest.TestCase):
    def test_actual_engine_inferred_knowledge_hypothetical_and_history_correction(self):
        target = Path(__file__).resolve().parents[4] / "packages/rust/target/debug"
        native = Native(target / "adj-lang-cli", target / "adj-verify")
        raw = (HERE / "draft.jsonl").read_bytes()
        groups = build.compile_groups(raw)
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            store = assets.Store(root / "cas")
            group = groups["precautions"]
            # Use a representative independent behavior control, not the same
            # evaluator as the compiler, to exercise a real negative mutation.
            historical = next(c for c in group["tests"] if c["name"] == "r11_amox_allergy_historical")
            original = store.install(build.omit_historical_allergy(group["spec"]), {"model_draft": raw},
                                     {"kind": "deliberate_mutation_control"}, [historical])
            corrected = store.install(group["spec"], {"model_draft": raw}, {"kind": "saved_model_knowledge_draft"}, [historical])
            self.assertFalse(assets.run_tests(store, original, root / "mutant-check", native)["passed"])
            self.assertTrue(assets.run_tests(store, corrected, root / "corrected-check", native)["passed"])
            card = next(c for c, _ in build.cards(raw) if c["id"] == "r11_amox_allergy")
            source, completion = assets.test_input(build.inputs(card, allergy_history=True, question=True))
            record = assets.create_case(root / "query", store, [original], source, completion, native,
                                        {"kind": "typed_test_only"}, allow_candidate=True)
            changed = assets.revise_case(root / "query", root / "revised", store, native,
                                         reason="Restore omitted historical allergy variant; deliberate mutation control", assets=[corrected])
            self.assertTrue(record["fully_verified"] and changed["fully_verified"])
            self.assertEqual((root / "query/interpretation.json").read_bytes(), (root / "revised/interpretation.json").read_bytes())
            result = (root / "revised/result.json").read_text()
            self.assertIn("hypothetical_review_flag", result)
            verification = json.loads((root / "revised/verification.json").read_bytes())
            self.assertTrue(verification["fully_verified"])
            replay = assets.replay_case(root / "revised", store, native)
            self.assertEqual(replay["model_calls"], 0)


if __name__ == "__main__":
    unittest.main()
