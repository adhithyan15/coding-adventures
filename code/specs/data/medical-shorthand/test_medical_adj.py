"""Boundary and real-ADJ integration tests; all prose here is test-only.

No test contacts a teacher. Injected producers exercise orchestration and are
never represented as measured language-model accuracy. Native integration uses
the actual compiler, resolver, proof checker and explanation renderer.
"""

from __future__ import annotations

import ast
import copy
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import core
import demo
import model as local_model
import runtime
import synth

HERE = Path(__file__).resolve().parent


def fixture():
    return runtime.read(HERE / "fixtures/note.txt"), json.loads(runtime.read(HERE / "fixtures/interpretation.json"))


class CoreTests(unittest.TestCase):
    def test_utf8_offsets_are_bytes_and_preserve_line_endings(self):
        note = "é\r\nno SOB".encode()
        span = core.anchor(note, "no SOB", 0)
        self.assertEqual(span["start"], 4)
        self.assertEqual(note[span["start"]:span["end"]], b"no SOB")

    def test_repeated_quote_occurrence_is_explicit(self):
        self.assertEqual(core.anchor(b"CP; CP", "CP", 1)["start"], 4)
        with self.assertRaises(core.Invalid):
            core.anchor(b"CP; CP", "CP", 2)

    def test_quote_does_not_normalize_case_or_whitespace(self):
        for quote in ("No SOB", "no  SOB", "no dyspnea"):
            with self.subTest(quote=quote), self.assertRaises(core.Invalid):
                core.anchor(b"no SOB", quote, 0)

    def test_boolean_and_negative_occurrences_rejected(self):
        for occurrence in (True, -1, 1025, "0"):
            with self.subTest(occurrence=occurrence), self.assertRaises(core.Invalid):
                core.anchor(b"CP", "CP", occurrence)

    def test_unique_quotes_need_no_producer_arithmetic(self):
        source, obj = fixture()
        for item in obj["items"]:
            del item["occurrence"]
        validated = core.validate(source, obj)
        self.assertTrue(validated["complete"])
        repeated_source = source + source
        with self.assertRaisesRegex(core.Invalid, "exactly once"):
            core.validate(repeated_source, obj)

    def test_invalid_utf8_is_rejected(self):
        with self.assertRaises(UnicodeDecodeError):
            core.validate(b"\xff", {"items": [], "discards": []})

    def test_fixture_preserves_every_semantic_distinction(self):
        source, obj = fixture()
        interpreted = core.validate(source, obj)
        self.assertTrue(interpreted["complete"])
        program = core.emit(interpreted).decode()
        self.assertIn("shortness_of_breath, denied, certain, current", program)
        self.assertIn("mother, condition, diabetes", program)
        self.assertNotIn("patient, condition, diabetes", program)
        self.assertIn("pneumonia, affirmed, possible", program)
        self.assertNotIn("relate finding(patient, condition, pneumonia, affirmed, certain", program)
        self.assertIn("relate asked(patient, condition, pneumonia, unspecified)", program)

    def test_shorthand_omission_is_an_explicit_grounded_gap(self):
        source, obj = fixture()
        del obj["items"][1]
        interpreted = core.validate(source, obj)
        self.assertFalse(interpreted["complete"])
        self.assertIn("no SOB", interpreted["uninterpreted"][0]["quote"])
        self.assertIn("relate uninterpreted(fragment_0)", core.emit(interpreted).decode())

    def test_overlapping_evidence_is_supported(self):
        source, obj = fixture()
        obj["items"][0]["quote"] = source.decode().strip()
        self.assertTrue(core.validate(source, obj)["complete"])

    def test_query_markers_cannot_vanish_as_layout(self):
        interpreted = core.validate(b"?", {"items": [], "discards": []})
        self.assertFalse(interpreted["complete"])

    def test_adversarial_atoms_cannot_inject_adj(self):
        for field in ("subject", "predicate", "value"):
            source, obj = fixture()
            obj["items"][0][field] = 'x)\nimport "other.adj"'
            with self.subTest(field=field), self.assertRaises(core.Invalid):
                core.validate(source, obj)

    def test_unknown_fields_and_wrong_kinds_fail(self):
        source, obj = fixture()
        for mutation in ({"rules": []}, {"items": "wrong", "discards": []}, []):
            with self.subTest(mutation=mutation), self.assertRaises(core.Invalid):
                core.validate(source, mutation)
        obj["items"][0]["unexpected"] = True
        with self.assertRaises(core.Invalid):
            core.validate(source, obj)

    def test_uncertainty_and_question_cannot_become_certain_facts(self):
        source, obj = fixture()
        for index, certainty in ((0, "possible"), (2, "certain"), (3, "certain")):
            changed = copy.deepcopy(obj)
            changed["items"][index]["certainty"] = certainty
            with self.subTest(index=index), self.assertRaises(core.Invalid):
                core.validate(source, changed)

    def test_questions_assert_neither_positive_nor_negative_polarity(self):
        source, obj = fixture()
        for index, polarity in ((3, "affirmed"), (3, "denied"), (0, "unknown")):
            changed = copy.deepcopy(obj)
            changed["items"][index]["polarity"] = polarity
            with self.subTest(index=index, polarity=polarity), self.assertRaisesRegex(core.Invalid, "queries have unknown polarity"):
                core.validate(source, changed)

    def test_discard_requires_a_reason_and_keeps_its_bytes(self):
        obj = {"items": [], "discards": [{"quote": "boilerplate", "occurrence": 0, "reason": "nonmedical fixture"}]}
        validated = core.validate(b"boilerplate", obj)
        self.assertEqual(validated["discards"][0]["span"]["start"], 0)
        obj["discards"][0]["reason"] = ""
        with self.assertRaises(core.Invalid):
            core.validate(b"boilerplate", obj)

    def test_changed_policy_is_not_silently_accepted(self):
        source, obj = fixture()
        with self.assertRaises(core.Invalid):
            core.emit(core.validate(source, obj), b"different policy")

    def test_source_size_and_item_count_are_bounded(self):
        source, obj = fixture()
        for note in (b"", b"x" * (core.MAX_NOTE + 1)):
            with self.assertRaises(core.Invalid):
                core.validate(note, obj)
        obj["items"] *= 100
        with self.assertRaises(core.Invalid):
            core.validate(source, obj)

    def test_same_scenario_family_never_crosses_splits(self):
        families = {}
        for seed in (0, 117, 999):
            for index in range(1200):
                spec = core.make_spec(seed, index)
                prior = families.setdefault(spec["family"], spec["split"])
                self.assertEqual(prior, spec["split"])
        for i in range(0, 30, 3):
            specs = [core.make_spec(117, j) for j in range(i, i + 3)]
            self.assertEqual(len({s["family"] for s in specs}), 1)
            self.assertEqual(len({s["style"] for s in specs}), 3)

    def test_spec_comparison_detects_scope_and_polarity_errors(self):
        source, obj = fixture()
        spec = {"items": copy.deepcopy(obj["items"])}
        self.assertTrue(core.compare_spec(core.validate(source, obj), spec)["matches"])
        for field, value in (("polarity", "denied"), ("subject", "mother")):
            changed = copy.deepcopy(obj)
            changed["items"][0][field] = value
            self.assertFalse(core.compare_spec(core.validate(source, changed), spec)["matches"])


class NativeCase(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.native = runtime.Native(*runtime.default_binaries())

    def setUp(self):
        (HERE / "out").mkdir(exist_ok=True)
        self.temp = tempfile.TemporaryDirectory(dir=HERE / "out")
        self.root = Path(self.temp.name)
        self.source, self.obj = fixture()

    def tearDown(self):
        self.temp.cleanup()

    def bundle(self):
        bundle = self.root / "bundle"
        runtime.create(bundle, self.source, core.canonical(self.obj), {"kind": "test_fixture"}, self.native)
        return bundle


class NativeTests(NativeCase):
    def test_cli_fixture_and_replay_need_no_installed_model(self):
        out = self.root / "cli-bundle"
        self.assertEqual(demo.main(["fixture", "--out", str(out)]), 0)
        self.assertEqual(demo.main(["replay", str(out)]), 0)


    def test_real_engine_derives_workflow_and_preserves_unknown_answer(self):
        bundle = self.bundle()
        result = json.loads(runtime.read(bundle / "result.json"))
        queries = result["recall"]
        open_question = next(q for q in queries if q["query"].startswith("open_question("))
        self.assertEqual(open_question["answers"][0]["bindings"]["Value"], "pneumonia")
        self.assertGreaterEqual(len(open_question["answers"][0]["steps"]), 4)
        diagnosis = next(q for q in queries if q["query"].startswith("finding(patient, condition, pneumonia"))
        self.assertTrue(diagnosis["abstained"])
        verified = json.loads(runtime.read(bundle / "verification.json"))
        self.assertTrue(verified["fully_verified"])
        self.assertGreaterEqual(verified["totals"]["quotes_verified"], 5)
        explanation = runtime.read(bundle / "explanation.txt").decode()
        self.assertIn("open_question", explanation)
        self.assertIn("poss PNA", explanation)

    def test_replay_uses_no_model_and_leaves_bundle_unchanged(self):
        bundle = self.bundle()
        before = synth.record_files(bundle)
        report = runtime.replay(bundle, self.native)
        self.assertTrue(report["replayed"])
        self.assertEqual(report["model_calls"], 0)
        self.assertEqual(before, synth.record_files(bundle))

    def test_source_program_policy_and_output_tampering_rejected(self):
        bundle = self.bundle()
        for name in ("source.bin", "program.adj", "policy.txt", "result.json", "explanation.txt"):
            path = bundle / name
            saved = path.read_bytes()
            path.write_bytes(saved + b"altered")
            with self.subTest(name=name), self.assertRaises(core.Invalid):
                runtime.replay(bundle, self.native)
            path.write_bytes(saved)

    def test_rehashed_program_still_must_match_recorded_interpretation(self):
        bundle = self.bundle()
        manifest = json.loads(runtime.read(bundle / "manifest.json"))
        data = runtime.read(bundle / "program.adj") + b"? unsupported($X)\n"
        (bundle / "program.adj").write_bytes(data)
        manifest["files"]["program.adj"] = core.digest(data)
        (bundle / "manifest.json").write_bytes(core.canonical(manifest))
        with self.assertRaisesRegex(core.Invalid, "inconsistent"):
            runtime.replay(bundle, self.native)

    def test_rehashed_wrong_output_fails_execution_comparison(self):
        bundle = self.bundle()
        manifest = json.loads(runtime.read(bundle / "manifest.json"))
        (bundle / "result.json").write_bytes(b"{}\n")
        manifest["files"]["result.json"] = core.digest(b"{}\n")
        (bundle / "manifest.json").write_bytes(core.canonical(manifest))
        with self.assertRaisesRegex(core.Invalid, "CPU replay differs"):
            runtime.replay(bundle, self.native)

    def test_missing_snapshot_and_manifest_traversal_rejected(self):
        bundle = self.bundle()
        manifest = json.loads(runtime.read(bundle / "manifest.json"))
        manifest["files"]["../outside"] = core.digest(b"")
        (bundle / "manifest.json").write_bytes(core.canonical(manifest))
        with self.assertRaisesRegex(core.Invalid, "unsafe manifest"):
            runtime.replay(bundle, self.native)
        del manifest["files"]["../outside"]
        (bundle / "manifest.json").write_bytes(core.canonical(manifest))
        (bundle / f"snapshots/{core.digest(self.source)}").unlink()
        with self.assertRaises(core.Invalid):
            runtime.replay(bundle, self.native)

    def test_binary_and_software_pins_are_required(self):
        bundle = self.bundle()
        path = bundle / "manifest.json"
        original = json.loads(runtime.read(path))
        for key in ("binaries", "software"):
            changed = copy.deepcopy(original)
            changed[key] = {}
            path.write_bytes(core.canonical(changed))
            with self.subTest(key=key), self.assertRaises(core.Invalid):
                runtime.replay(bundle, self.native)

    def test_long_running_producer_cannot_pin_different_application_code(self):
        native = runtime.Native(*runtime.default_binaries())
        # Simulate an invocation that started under another implementation.
        # This modifies only this test's private binding, never module globals
        # or the actual source files shared with other running jobs.
        native.software = dict(native.software, **{"core.py": "different-startup-pin"})
        with self.assertRaisesRegex(core.Invalid, "implementation changed"):
            runtime.create(self.root / "refused", self.source, core.canonical(self.obj), {}, native)
        self.assertFalse((self.root / "refused").exists())

    def test_missing_source_text_becomes_review_rule(self):
        del self.obj["items"][1]
        bundle = self.bundle()
        result = json.loads(runtime.read(bundle / "result.json"))
        query = next(q for q in result["recall"] if q["query"].startswith("needs_review("))
        self.assertTrue(query["answers"])

    def test_clarification_does_not_cross_predicates(self):
        self.obj["items"][2]["predicate"] = "symptom"
        bundle = self.bundle()
        result = json.loads(runtime.read(bundle / "result.json"))
        query = next(q for q in result["recall"] if q["query"].startswith("open_question("))
        self.assertTrue(query["abstained"])

    def test_current_question_cannot_be_answered_by_historical_finding(self):
        self.obj["items"][2].update(kind="fact", certainty="certain", time="historical")
        self.obj["items"][3]["time"] = "current"
        bundle = self.bundle()
        result = json.loads(runtime.read(bundle / "result.json"))
        answer = next(q for q in result["recall"] if q["query"].startswith("finding(patient, condition, pneumonia"))
        self.assertTrue(answer["abstained"])

    def test_explicitly_scoped_question_can_be_answered_by_matching_finding(self):
        self.obj["items"][2].update(kind="fact", certainty="certain")
        self.obj["items"][3]["time"] = "current"
        bundle = self.bundle()
        result = json.loads(runtime.read(bundle / "result.json"))
        answer = next(q for q in result["recall"] if q["query"].startswith("finding(patient, condition, pneumonia"))
        self.assertEqual(answer["answers"][0]["bindings"]["Polarity"], "affirmed")

    def test_question_can_retrieve_an_explicit_negative_finding(self):
        self.source = self.source.replace(b"poss PNA", b"no PNA")
        self.obj["items"][2].update(kind="fact", certainty="certain", polarity="denied", quote="no PNA")
        self.obj["items"][3]["time"] = "current"
        bundle = self.bundle()
        result = json.loads(runtime.read(bundle / "result.json"))
        answer = next(q for q in result["recall"] if q["query"].startswith("finding(patient, condition, pneumonia"))
        self.assertEqual(answer["answers"][0]["bindings"]["Polarity"], "denied")

    def test_current_question_does_not_link_historical_uncertainty(self):
        self.obj["items"][2]["time"] = "historical"
        self.obj["items"][3]["time"] = "current"
        bundle = self.bundle()
        result = json.loads(runtime.read(bundle / "result.json"))
        query = next(q for q in result["recall"] if q["query"].startswith("open_question("))
        self.assertTrue(query["abstained"])

    def test_existing_bundle_is_never_overwritten(self):
        bundle = self.bundle()
        with self.assertRaises(FileExistsError):
            runtime.create(bundle, self.source, core.canonical(self.obj), {}, self.native)

    def test_private_outputs_ignore_a_permissive_umask(self):
        out = self.root / "private"
        script = "import os, sys, demo; os.umask(0o022); demo.main(['fixture', '--out', sys.argv[1]])"
        result = subprocess.run([sys.executable, "-c", script, str(out)], cwd=HERE, capture_output=True, check=False)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(out.stat().st_mode & 0o777, 0o700)
        for path in out.rglob("*"):
            self.assertEqual(path.stat().st_mode & 0o777, 0o700 if path.is_dir() else 0o600, path)


class TestProducer:
    """Test-only renderer/extractor; source bytes never leave temporary tests."""
    def __init__(self, fail_after=None, invalid=False):
        self.metadata = {"kind": "test_fixture", "weights_sha256": "test-only"}
        self.calls = 0
        self.fail_after = fail_after
        self.invalid = invalid
        self.expected = None

    def render(self, specification):
        if self.fail_after is not None and self.calls >= self.fail_after:
            raise InterruptedError("simulated interrupted worker")
        self.calls += 1
        self.expected = specification
        return b"test-only evidence", self.metadata

    def extract(self, source):
        if self.invalid:
            return b"invalid JSON", self.metadata
        rows = [dict(item, quote=source.decode(), occurrence=0) for item in self.expected["items"]]
        return core.canonical({"items": rows, "discards": []}), self.metadata


class PipelineTests(NativeCase):
    def test_resume_does_not_call_producer_for_completed_cases(self):
        run = self.root / "run"
        first = TestProducer(fail_after=1)
        with self.assertRaises(InterruptedError):
            synth.run(run, 117, 3, first, self.native)
        second = TestProducer()
        report = synth.run(run, 117, 3, second, self.native, resume=True)
        self.assertEqual(report["resumed"], 1)
        self.assertEqual(second.calls, 2)
        self.assertEqual(report["candidate_needs_human_review"], 3)
        self.assertEqual(report["training_examples_exported"], 0)

    def test_changed_config_and_corrupt_resume_fail(self):
        run = self.root / "run"
        model = TestProducer()
        synth.run(run, 117, 1, model, self.native)
        with self.assertRaises(core.Invalid):
            synth.run(run, 118, 1, model, self.native, resume=True)
        with self.assertRaises(core.Invalid):
            synth.run(run, 117, 1, model, self.native)
        source = next((run / "cases").glob("*/*/source.bin"))
        source.write_bytes(b"changed")
        with self.assertRaises(core.Invalid):
            synth.run(run, 117, 1, model, self.native, resume=True)

    def test_invalid_generation_is_a_counted_rejection(self):
        run = self.root / "run"
        report = synth.run(run, 117, 1, TestProducer(invalid=True), self.native)
        self.assertEqual(report["rejected"], 1)
        record = json.loads(runtime.read(next((run / "cases").glob("*/*/record.json"))))
        self.assertIn("error", record["detail"])

    def test_fixture_outputs_cannot_be_exported_even_with_review(self):
        run = self.root / "run"
        synth.run(run, 117, 1, TestProducer(), self.native)
        path = next((run / "cases").glob("*/*/record.json"))
        review = [{"candidate_sha256": core.digest(runtime.read(path)), "approved": True,
                   "review_kind": "human", "reviewer": "test-only reviewer"}]
        with self.assertRaisesRegex(core.Invalid, "local open-weights"):
            synth.export(run, review, self.root / "training", self.native)

    def simulated_local_run(self):
        # An explicitly injected test double simulates the local producer's
        # metadata for export-contract tests. All generated files are confined
        # to this test's TemporaryDirectory and removed afterwards.
        producer = TestProducer()
        teacher = local_model.teachers()["B"]
        producer.metadata = {"kind": "local_open_weights", "weights_sha256": teacher.sha256,
                             "model": teacher.renderer_id, "licence": teacher.licence}
        root = self.root / "run"
        synth.run(root, 117, 1, producer, self.native)
        path = next((root / "cases").glob("*/*/record.json"))
        review = {"candidate_sha256": core.digest(runtime.read(path)), "approved": True,
                  "review_kind": "human", "reviewer": "simulated reviewer in test only"}
        return root, review

    def test_export_requires_matching_explicit_human_review(self):
        run, review = self.simulated_local_run()
        for bad in (dict(review, approved=False), dict(review, review_kind="model"),
                    dict(review, candidate_sha256="wrong"), dict(review, reviewer="")):
            with self.subTest(review=bad), self.assertRaises(core.Invalid):
                synth.export(run, [bad], self.root / "training", self.native)
        manifest = synth.export(run, [review], self.root / "training", self.native)
        self.assertEqual(manifest["examples"], 1)
        row = json.loads(runtime.read(self.root / "training/train-000000.jsonl"))
        self.assertEqual(row["split"], "train")
        self.assertIn("adj_program", row)
        self.assertIn("items", row["target"])

    def test_duplicate_review_is_not_silently_accepted(self):
        run, review = self.simulated_local_run()
        with self.assertRaisesRegex(core.Invalid, "duplicate review"):
            synth.export(run, [review, review], self.root / "training", self.native)

    def test_relabelled_held_out_record_is_not_training_eligible(self):
        run, review = self.simulated_local_run()
        path = next((run / "cases").glob("*/*/record.json"))
        record = json.loads(runtime.read(path))
        record["family"] = "altered-family"
        path.write_bytes(core.canonical(record))
        review["candidate_sha256"] = core.digest(runtime.read(path))
        with self.assertRaisesRegex(core.Invalid, "metadata differs"):
            synth.export(run, [review], self.root / "training", self.native)

    def test_held_out_case_cannot_be_exported_after_record_split_is_changed(self):
        producer = TestProducer()
        teacher = local_model.teachers()["B"]
        producer.metadata = {"kind": "local_open_weights", "weights_sha256": teacher.sha256,
                             "model": teacher.renderer_id, "licence": teacher.licence}
        seed = next(s for s in range(100) if core.make_spec(s, 0)["split"] != "train")
        root = self.root / "held-out"
        synth.run(root, seed, 1, producer, self.native)
        path = next((root / "cases").glob("*/*/record.json"))
        record = json.loads(runtime.read(path))
        review = {"candidate_sha256": core.digest(runtime.read(path)), "approved": True,
                  "review_kind": "human", "reviewer": "test-only reviewer"}
        with self.assertRaisesRegex(core.Invalid, "held-out"):
            synth.export(root, [review], self.root / "training", self.native)
        record["split"] = "train"
        path.write_bytes(core.canonical(record))
        review["candidate_sha256"] = core.digest(runtime.read(path))
        with self.assertRaisesRegex(core.Invalid, "metadata differs"):
            synth.export(root, [review], self.root / "training", self.native)


class ScriptedModel(local_model.LocalModel):
    """An injected completion function, without a native model or weights."""
    def __init__(self, completions):
        self.here = HERE
        self.metadata = {"kind": "test_fixture"}
        self.completions = iter(completions)
        self.requests = []

    def complete(self, prompt, payload, schema, max_tokens):
        self.requests.append(json.loads(payload))
        return next(self.completions)


class ModelAdapterTests(unittest.TestCase):
    def test_declarative_teacher_pins_match_the_existing_registry(self):
        pins = json.loads(runtime.read(HERE / "teacher_pins.json"))
        repo = HERE.parents[3]
        source = runtime.read(repo / pins["source"])
        self.assertEqual(core.digest(source), pins["source_sha256"])
        tree = ast.parse(source)
        assignment = next(n for n in tree.body if isinstance(n, ast.Assign)
                          and any(isinstance(t, ast.Name) and t.id == "TEACHERS" for t in n.targets))
        fields = ("tag", "family", "repo", "revision", "filename", "licence", "sha256", "chat_suffix")
        for key, call in zip(assignment.value.keys, assignment.value.values, strict=True):
            record = dict(zip(fields, [ast.literal_eval(v) for v in call.args], strict=False))
            record.setdefault("chat_suffix", "")
            self.assertEqual(pins["teachers"][ast.literal_eval(key)], record)

    def test_schema_binds_kind_to_certainty_and_does_not_ask_for_offsets(self):
        schema = local_model.extraction_schema()
        alternatives = schema["properties"]["items"]["items"]["oneOf"]
        mapping = {obj["properties"]["kind"]["const"]: obj["properties"]["certainty"]["const"] for obj in alternatives}
        self.assertEqual(mapping, {"fact": "certain", "uncertainty": "possible", "query": "unknown"})
        self.assertTrue(all("occurrence" not in obj["properties"] for obj in alternatives))

    def test_invalid_extraction_gets_bounded_feedback_with_attempts_recorded(self):
        source, obj = fixture()
        adapter = ScriptedModel(["invalid", core.canonical(obj).decode()])
        completion, metadata = adapter.extract(source)
        self.assertEqual(json.loads(completion), obj)
        self.assertEqual(len(metadata["attempts"]), 2)
        self.assertIn("validation_error", metadata["attempts"][0])
        self.assertEqual(adapter.requests[1]["medical_note"], source.decode())

    def test_omitted_text_is_reported_back_to_the_producer(self):
        source, obj = fixture()
        incomplete = copy.deepcopy(obj)
        del incomplete["items"][1]
        adapter = ScriptedModel([core.canonical(incomplete).decode(), core.canonical(obj).decode()])
        adapter.extract(source)
        self.assertIn("no SOB", adapter.requests[1]["validation_error"])

    def test_retry_budget_is_finite(self):
        source, _ = fixture()
        adapter = ScriptedModel(["invalid"] * 3)
        raw, metadata = adapter.extract(source)
        self.assertEqual(raw, b"invalid")
        self.assertEqual(len(metadata["attempts"]), 3)

    def test_long_input_is_rejected_before_a_model_call(self):
        adapter = ScriptedModel([])
        with self.assertRaises(core.Invalid):
            adapter.extract(b"x" * 4097)
        self.assertFalse(adapter.requests)

    def test_renderer_does_not_assign_extraction_labels(self):
        adapter = ScriptedModel([json.dumps({"text": "test-only rendered source"})])
        source, metadata = adapter.render(core.make_spec(117, 0))
        self.assertEqual(source, b"test-only rendered source")
        self.assertIn("prompt_sha256", metadata)

    def test_unpinned_weights_fail_before_loading_llama(self):
        with self.assertRaisesRegex(core.Invalid, "weights do not match"):
            local_model.LocalModel(HERE / "fixtures/note.txt")


if __name__ == "__main__":
    unittest.main()
