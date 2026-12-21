"""Test-only rules and source strings; none are clinical or training data."""
import copy
import json
import tempfile
import unittest
from pathlib import Path

import core
from . import assets as a
from . import rulebook as r


def spec(name="fixture", polarity="affirmed", revision="v1"):
    return {"name": name, "specialty": "test_only", "revision": revision,
            "applicability": {"population": "infrastructure fixture", "jurisdiction": "none",
                              "source_date": "not clinical", "limitations": "not medical advice or training data"},
            "signatures": {"flag": 1},
            "rules": [{"head": {"predicate": "flag", "args": ["$Subject"]},
                       "when": [{"predicate": "finding", "args": ["$Subject", "symptom", "chest_pain", polarity, "certain", "current"]}],
                       "support": {"source": "policy", "quote": "Fixture flag policy.", "occurrence": 0}}],
            "queries": [{"predicate": "flag", "args": ["$Subject"]}]}


SOURCES = {"policy": b"Fixture flag policy.\n"}


class RulebookTests(unittest.TestCase):
    def test_package_delimiters_and_generated_view_names_are_reserved(self):
        with self.assertRaises(core.Invalid):
            r.compile_spec(spec(name="fixture__nested"), SOURCES)
        altered = spec()
        altered["signatures"]["input__finding"] = 6
        with self.assertRaises(core.Invalid):
            r.compile_spec(altered, SOURCES)

    def test_input_scope_is_a_cpu_view_not_a_model_guess(self):
        altered = spec()
        altered["inputs"] = ["finding"]
        altered["input_constraints"] = {"finding": [["patient"], None, None, ["affirmed"], ["certain"], ["current"]]}
        compiled = r.compile_spec(altered, SOURCES)
        self.assertIn(b"fixture__input__finding(patient, $Slot1, $Slot2, affirmed, certain, current)", compiled)
        self.assertIn(b"when: fixture__input__finding($Subject", compiled)
        self.assertIn(b"input_interface", compiled)
        altered["input_constraints"]["finding"][0] = ["bad argument"]
        with self.assertRaises(core.Invalid):
            r.compile_spec(altered, SOURCES)

    def test_input_view_expansions_and_undeclared_cross_package_reads_are_bounded(self):
        altered = spec()
        altered["inputs"] = ["finding"]
        choices = sorted(f"value_{i}" for i in range(64))
        altered["input_constraints"] = {"finding": [choices, choices, None, None, None, None]}
        with self.assertRaises(core.Invalid):
            r.compile_spec(altered, SOURCES)
        altered = spec()
        altered["inputs"] = ["flag"]
        with self.assertRaises(core.Invalid):
            r.compile_spec(altered, SOURCES)

    def test_finite_output_domains_are_checked_by_compiler_and_decoder(self):
        from .author import authoring_schema
        altered = spec()
        altered["relation_domains"] = {"flag": [["patient"]]}
        with self.assertRaises(core.Invalid):
            r.compile_spec(altered, SOURCES)
        altered["rules"][0]["head"]["args"] = ["patient"]
        r.compile_spec(altered, SOURCES)
        base = {k: v for k, v in altered.items() if k != "rules"}
        authoring_schema(base)
        malformed = {**base, "signatures": {"flag": 10**12}}
        with self.assertRaises(core.Invalid):
            authoring_schema(malformed)

    def test_shared_reader_vocabulary_prevents_unknown_rule_concepts(self):
        from .contract import schema
        from .test_contract import record
        altered = spec()
        altered["vocabulary"] = schema([record()])
        r.compile_spec(altered, SOURCES)
        altered["rules"][0]["when"][0]["args"][2] = "different_concept"
        with self.assertRaises(core.Invalid):
            r.compile_spec(altered, SOURCES)

    def test_namespace_and_exact_source_grounding(self):
        program = r.compile_spec(spec(), SOURCES)
        self.assertIn(b"fixture__flag($Subject)", program)
        self.assertIn(core.digest(SOURCES["policy"]).encode(), program)
        self.assertIn(b'quote "Fixture flag policy." at 0', program)

    def test_source_mismatch_and_unsafe_variables_fail_closed(self):
        altered = spec()
        altered["rules"][0]["support"]["quote"] = "Absent policy."
        with self.assertRaises(core.Invalid):
            r.compile_spec(altered, SOURCES)
        altered = spec()
        altered["rules"][0]["head"]["args"] = ["$Unbound"]
        with self.assertRaises(core.Invalid):
            r.compile_spec(altered, SOURCES)

    def test_no_executable_strings_unknown_arity_or_reserved_head(self):
        for change in ("run('command')", "a); relate forged(x)", 12, "$lowercase"):
            altered = spec()
            altered["rules"][0]["head"]["args"] = [change]
            with self.assertRaises(core.Invalid):
                r.compile_spec(altered, SOURCES)
        altered = spec()
        altered["rules"][0]["head"] = {"predicate": "finding", "args": ["x"] * 6}
        with self.assertRaises(core.Invalid):
            r.compile_spec(altered, SOURCES)
        altered = spec()
        altered["signatures"]["finding"] = 4
        with self.assertRaises(core.Invalid):
            r.compile_spec(altered, SOURCES)

    def test_quantities_and_arithmetic_are_explicitly_unsupported(self):
        altered = spec()
        altered["rules"][0]["when"][0]["args"][2] = "2 mg"
        with self.assertRaises(core.Invalid):
            r.compile_spec(altered, SOURCES)

    def test_ground_rulebook_facts_are_supported_with_warrants(self):
        altered = spec()
        altered["rules"][0]["when"] = []
        altered["rules"][0]["head"]["args"] = ["fixture_fact"]
        self.assertIn(b"relate fixture__flag(fixture_fact)", r.compile_spec(altered, SOURCES))


class StoreTests(unittest.TestCase):
    def test_conflicts_uncertainty_and_unanswered_queries_are_explicit(self):
        from .test_contract import record
        from .contract import schema
        row = record()
        item = {k: row["items"][0][k] for k in schema([row])}
        completion = {"items": [{**item, "quote": row["text"], "occurrence": 0},
                                  {**item, "quote": row["text"], "occurrence": 0, "polarity": "denied"},
                                  {**item, "quote": row["text"], "occurrence": 0, "kind": "query", "certainty": "unknown", "polarity": "unknown"}],
                      "discards": []}
        interpreted = core.validate(row["text"].encode(), completion)
        review = a.review_requirements(interpreted)
        self.assertTrue(review["requires_review"])
        self.assertEqual(len(review["contradictory_scopes"]), 1)
        self.assertEqual(review["unanswered_queries"], [2])

    def test_install_reuse_and_changed_revision_gets_new_identity(self):
        with tempfile.TemporaryDirectory() as directory:
            store = a.Store(Path(directory))
            first = store.install(spec(), SOURCES, {"kind": "fixture"})
            size = store.written
            self.assertEqual(first, store.install(spec(), SOURCES, {"kind": "fixture"}))
            self.assertEqual(store.written, size)
            self.assertGreater(store.reused, 0)
            second = store.install(spec(revision="v2"), SOURCES, {"kind": "fixture"})
            self.assertNotEqual(first, second)
            self.assertEqual(store.load(first)[0]["spec"]["revision"], "v1")

    def test_tamper_missing_objects_and_path_strings_are_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            store = a.Store(Path(directory))
            identity = store.put(b"test-only object")
            (store.objects / identity).write_bytes(b"changed")
            with self.assertRaises(core.Invalid):
                store.get(identity)
            for digest in ("../file", "A" * 64, "0" * 64):
                with self.assertRaises(core.Invalid):
                    store.get(digest)

    def test_unreviewed_execution_requires_explicit_opt_in(self):
        with tempfile.TemporaryDirectory() as directory:
            store = a.Store(Path(directory))
            with self.assertRaises(core.Invalid):
                a.create_case(Path(directory) / "case", store, [], b"unused", b"{}", None, {})

    def test_multiple_packages_are_namespaced_and_two_revisions_are_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            store = a.Store(Path(directory))
            first = store.install(spec("one"), SOURCES, {})
            second = store.install(spec("two"), SOURCES, {})
            completion = core.canonical({"items": [], "discards": []})
            program, _ = a.assemble(store, [first, second], b"uninterpreted", completion)
            self.assertIn(b"one__flag", program)
            self.assertIn(b"two__flag", program)
            newer = store.install(spec("one", revision="v2"), SOURCES, {})
            with self.assertRaises(core.Invalid):
                a.assemble(store, [first, newer], b"uninterpreted", completion)

    def test_manifest_mutation_does_not_bypass_structural_recompilation(self):
        with tempfile.TemporaryDirectory() as directory:
            store = a.Store(Path(directory))
            identity = store.install(spec(), SOURCES, {})
            original, _ = store.load(identity)
            altered = copy.deepcopy(original)
            altered["compiled_adj"] = store.put(b"relate not_the_spec(x)\n")
            forged = store.put(core.canonical(altered))
            with self.assertRaises(core.Invalid):
                store.load(forged)
            altered = copy.deepcopy(original)
            altered["status"] = "reviewed"
            with self.assertRaises(core.Invalid):
                store.load(store.put(core.canonical(altered)))

    def test_store_does_not_follow_symlink_objects(self):
        with tempfile.TemporaryDirectory() as directory:
            store = a.Store(Path(directory) / "cas")
            target = Path(directory) / "outside"
            target.write_bytes(b"outside")
            identity = core.digest(b"outside")
            (store.objects / identity).symlink_to(target)
            with self.assertRaises(core.Invalid):
                store.get(identity)


class NativeAssetsTests(unittest.TestCase):
    def setUp(self):
        from runtime import Native
        target = Path(__file__).resolve().parents[4] / "packages/rust/target/debug"
        if not all((target / name).is_file() for name in ("adj-lang-cli", "adj-verify")):
            self.skipTest("native ADJ binaries are required for integration checks")
        self.native = Native(target / "adj-lang-cli", target / "adj-verify")

    def test_cpu_execution_revision_replay_and_correction_are_model_free(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            store = a.Store(root / "cas")
            first = store.install(spec(), SOURCES, {"kind": "test_only"})
            source = b"current CP"
            item = {"kind": "fact", "subject": "patient", "predicate": "symptom", "value": "chest_pain",
                    "polarity": "affirmed", "certainty": "certain", "time": "current", "quote": source.decode(), "occurrence": 0}
            completion = core.canonical({"items": [item], "discards": []})
            a.create_case(root / "original", store, [first], source, completion, self.native, {}, allow_candidate=True)
            self.assertEqual(a.replay_case(root / "original", store, self.native)["model_calls"], 0)
            self.assertIn(b"fixture__flag", (root / "original/result.json").read_bytes())
            second = store.install(spec(polarity="denied", revision="v2"), SOURCES, {})
            a.revise_case(root / "original", root / "new_rule", store, self.native, reason="Test-only rule correction", assets=[second])
            self.assertNotEqual((root / "original/result.json").read_bytes(), (root / "new_rule/result.json").read_bytes())
            a.replay_case(root / "original", store, self.native)
            a.replay_case(root / "new_rule", store, self.native)
            revised = core.canonical({"items": [{**item, "polarity": "denied"}], "discards": []})
            a.revise_case(root / "new_rule", root / "corrected", store, self.native, reason="Test-only interpretation correction", completion=revised)
            self.assertNotEqual((root / "new_rule/result.json").read_bytes(), (root / "corrected/result.json").read_bytes())
            a.replay_case(root / "corrected", store, self.native)
            self.assertEqual(json.loads((root / "corrected/record.json").read_bytes())["parent"]["kind"], "interpretation_correction")

    def test_independent_tests_reject_a_structurally_valid_wrong_rule(self):
        from .author import author
        from .test_contract import record
        from .contract import ATTRIBUTES
        finding = {k: record()["items"][0][k] for k in ATTRIBUTES}
        tests = [{"name": "current", "findings": [finding],
                  "expected": [{"predicate": "flag", "args": ["patient"]}]},
                 {"name": "historical", "findings": [{**finding, "time": "historical"}], "expected": []}]
        wrong = spec()
        wrong["rules"][0]["when"][0]["args"][-1] = "$AnyTime"
        class Producer:
            metadata = {"kind": "test_only_fake", "training_eligible": False}
            def complete(self, *_args):
                return json.dumps({"rules": wrong["rules"]})
        base = {k: v for k, v in wrong.items() if k != "rules"}
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            result = author(root / "author", a.Store(root / "cas"), Producer(), SOURCES["policy"], base, tests, self.native)
            # The fake uses source ID policy rather than the author's guideline;
            # source validation rejects it before it can become an executable asset.
            self.assertEqual(result["status"], "rejected")
        wrong["rules"][0]["support"]["source"] = "guideline"
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            result = author(root / "author", a.Store(root / "cas"), Producer(), SOURCES["policy"], base, tests, self.native)
            self.assertEqual(result["status"], "candidate")
            self.assertFalse(result["validation"]["passed"])
            self.assertEqual([x["passed"] for x in result["validation"]["tests"]], [True, False])

    def test_shared_subject_variable_cannot_cross_a_patient_scope_contract(self):
        from .contract import ATTRIBUTES
        from .test_contract import record
        item = {k: record()["items"][0][k] for k in ATTRIBUTES}
        controls = [{"name": "patient", "findings": [item], "expected": [{"predicate": "flag", "args": ["patient"]}]},
                    {"name": "mother", "findings": [{**item, "subject": "mother"}], "expected": []}]
        # The original variable is perfectly valid Datalog, but too broad for
        # this output contract. The CPU-filtered view fixes its permitted scope.
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            store = a.Store(root / "cas")
            original = store.install(spec(), SOURCES, {"kind": "test_only"}, controls)
            self.assertFalse(a.run_tests(store, original, root / "unscoped", self.native)["passed"])
            scoped = {**spec(), "inputs": ["finding"],
                      "input_constraints": {"finding": [["patient"], None, None, ["affirmed"], ["certain"], ["current"]]}}
            fixed = store.install(scoped, SOURCES, {"kind": "structural_scope_correction"}, controls)
            self.assertTrue(a.run_tests(store, fixed, root / "scoped", self.native)["passed"])


if __name__ == "__main__":
    unittest.main()
