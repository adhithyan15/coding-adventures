"""Actual local capture once; immutable returned bytes feed independent controls.

Only this test controller owns paths, processes and environment. The reusable
entry receives one explicit callback, not those ambient services. Cached captures
below are labelled controlled LOCAL fixtures, never fresh producer/public proof.
"""

import copy
import hashlib
import json
import math
import os
import sys
import unittest
from pathlib import Path

import test_public_cli as cli_tests
from scalar_affine_vm_experiment.lifecycle import compact_bytes
from scalar_affine_vm_experiment.producer_qualification import (
    INSTRUMENT_PATH,
    TEST_PATH,
    TESTS,
    run_local_producer_output_check,
)
from scalar_affine_vm_experiment.release_descriptor import CAPS

ROOT = Path(__file__).resolve().parents[5]
APP = Path(__file__).resolve().parents[1]


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def read_ten(path):
    """Selected exact reads, capped before accepting each application byte map."""
    result = {}
    for name, limit in CAPS.items():
        with (path / name).open("rb") as handle:
            raw = handle.read(limit + 1)
        if not 0 < len(raw) <= limit:
            raise AssertionError("actual CLI member cap: " + name)
        result[name] = raw
    return result


def actual_controller():
    revision = os.environ.get("NN59_LOCAL_SOURCE_REVISION")
    if revision is None:
        raise AssertionError("controller must supply exact local source revision")
    original_context = cli_tests._context
    case = cli_tests.PublicLifecycleCliTests(TESTS[0].split(".")[-1])
    case.setUp()
    cleanup = case.doCleanups
    case.doCleanups = lambda: None
    case.setUp = lambda: None
    case.tearDown = lambda: None
    contexts = {}

    def real_context(run_id):
        doc = json.loads(original_context(run_id))
        doc["source_revision"] = revision
        raw = compact_bytes(doc).decode()
        contexts[run_id] = raw
        return raw

    full_context = json.loads(real_context("full-run"))
    sources = list(full_context["source_files"])
    sources.extend({"path": p, "sha256": sha((ROOT / p).read_bytes())} for p in (TEST_PATH, INSTRUMENT_PATH))
    sources.sort(key=lambda row: row["path"])
    origins = [{"test_id": TESTS[0], "path": TEST_PATH, "sha256": sha((ROOT / TEST_PATH).read_bytes())},
               {"test_id": "nn59-instrumented-cli", "path": INSTRUMENT_PATH, "sha256": sha((ROOT / INSTRUMENT_PATH).read_bytes())}]
    commands = [
        ["train", "--run-root", str(case.run_root), "--context-json", real_context("full-run")],
        ["train", "--run-root", str(case.run_root), "--context-json", real_context("checkpoint-137"), "--checkpoint-at", "137"],
        ["train", "--run-root", str(case.run_root), "--context-json", real_context("prefix-137"), "--checkpoint-at", "137"],
        ["resume", "--run-root", str(case.run_root), "--source-run-id", "checkpoint-137", "--context-json", real_context("resumed-run")],
        ["infer", "--bundle-root", str(case.run_root / "full-run"), "--input-file", str(case.run_root / "full-run/inference-input.json"), "--output-root", str(case.root / "exact-asset-infer"), "--expected-inventory-sha256", "<inventory-sha256>"],
    ]
    names = ("full", "checkpoint", "prefix", "resume", "infer")
    plan = {"format": "NN59-local-output-plan-v1", "mode": "LOCAL_DEVELOPMENT", "source_revision": revision,
            "source_files": sources,
            "tool": {"name": "python", "version": ".".join(map(str, sys.version_info[:3])), "abi": sys.implementation.cache_tag,
                     "platform": sys.platform, "sha256": sha(Path(sys.executable).read_bytes())},
            "context": full_context,
            "inputs": [{"name": n, "bytes": len(p.read_bytes()), "sha256": sha(p.read_bytes())} for n, p in sorted([
                ("dataset.jsonl", ROOT / "code/datasets/scalar-threshold-v1/rows.jsonl"),
                ("graph.json", APP / "graph.json"), ("run-config.json", APP / "run-config.json")])],
            "test_origins": origins,
            "commands": [{"command_id": name, "argv": argv, "cwd_id": "nn59-root"} for name, argv in zip(names, commands, strict=True)]}
    invocations = []
    invoke = case._invoke

    def observe(argv, **options):
        process, steps = invoke(argv, **options)
        invocations.append({"argv": argv, "returncode": process.returncode, "stdout": process.stdout,
                            "stderr": process.stderr, "steps": steps, "compilations": case.last_compilations,
                            "forwards": case.last_forwards})
        return process, steps

    case._invoke = observe
    captured = []

    def capture(raw):
        if raw != compact_bytes(plan):
            raise AssertionError("controller command plan changed")
        cli_tests._context = real_context
        try:
            result = unittest.TestResult()
            case.run(result)
            if result.testsRun != 1 or result.errors or result.failures:
                raise AssertionError((result.testsRun, result.errors, result.failures))
            full = case.run_root / "full-run"
            process, _ = case._invoke([*commands[-1][:-1], sha((full / "inventory.json").read_bytes())], instrumented=True)
            case._require_success(process, "exact captured-asset inference")
            selected = [invocations[i] for i in (0, 1, 2, 3, 7)]
            records = [{"command_id": name, "argv": row["argv"], "cwd_id": "nn59-root",
                        **{key: row[key] for key in ("returncode", "stdout", "stderr", "steps", "compilations", "forwards")}}
                       for name, row in zip(names, selected, strict=True)]
            observation = {"format": "NN59-local-output-observation-v1", **{k: plan[k] for k in ("source_revision", "source_files", "tool", "test_origins")},
                           "tests": [{"id": case.id(), "outcome": "pass"}], "commands": records}
            output = (compact_bytes(observation), read_ten(full), (case.run_root / "checkpoint-137/resume-checkpoint.json").read_bytes(),
                      read_ten(case.run_root / "resumed-run"), (case.root / "exact-asset-infer/inference-output.json").read_bytes())
            captured.append(output)
            return output
        finally:
            cli_tests._context = original_context
            cleanup()

    return plan, capture, captured


class CapturedProducerOutputTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.plan, callback, cls.captures = actual_controller()
        cls.admission = json.loads(run_local_producer_output_check(compact_bytes(cls.plan), capture=callback))
        cls.actual = cls.captures[0]
        print("NN59_LOCAL_OUTPUT_MEASURES " + json.dumps({"source_records": len(cls.plan["source_files"]),
              "context_records": len(cls.plan["context"]["source_files"]), "context_bytes": len(compact_bytes(cls.plan["context"])),
              "plan_bytes": len(compact_bytes(cls.plan)), "observation_bytes": len(cls.actual[0]),
              "ten_bytes": sum(map(len, cls.actual[1].values()))}))

    def changed(self, edit=None, files=None, prefix=None, resumed=None, inference=None):
        obs = json.loads(self.actual[0])
        if edit:
            edit(obs)
        return (compact_bytes(obs), self.actual[1] if files is None else files,
                self.actual[2] if prefix is None else prefix, self.actual[3] if resumed is None else resumed,
                self.actual[4] if inference is None else inference)

    def refuse(self, result, marker):
        with self.assertRaisesRegex(ValueError, marker):
            run_local_producer_output_check(compact_bytes(self.plan), capture=lambda _: result)

    def test_actual_entry_keeps_local_flags_and_only_one_capture(self):
        self.assertEqual(len(self.captures), 1)
        self.assertEqual(self.admission["status"], "LOCAL_DEVELOPMENT")
        for name in ("producer_qualified", "descriptor_admitted", "publishable"):
            self.assertIs(self.admission[name], False)
        self.assertIsNone(self.admission["evidence_commit"])
        self.assertEqual(len(self.admission["payloads"]), 10)

    def test_every_observed_arithmetic_field_matches_independent_fraction_oracle(self):
        actual = json.loads(self.actual[0])["commands"][0]["steps"]
        expected = cli_tests._fraction_steps(400)
        for row, rational in zip(actual, expected, strict=True):
            for field in ("prediction", "loss"):
                self.assertAlmostEqual(row[field], float(rational[field]), delta=1e-12)
            for field in ("before_parameters", "after_parameters"):
                for parameter in ("weight", "bias"):
                    self.assertAlmostEqual(row[field][parameter], float(rational[field][parameter]), delta=1e-12)

    def test_six_single_field_tampers_reach_named_numeric_observer(self):
        fields = [("prediction",), ("loss",), ("before_parameters", "weight"), ("before_parameters", "bias"),
                  ("after_parameters", "weight"), ("after_parameters", "bias")]
        for path in fields:
            def edit(obs):
                row = obs["commands"][0]["steps"][17]
                target = row if len(path) == 1 else row[path[0]]
                target[path[-1]] += 0.125
            with self.subTest(field=path):
                self.refuse(self.changed(edit), "full " + r"\.".join(path))

    def test_target_update_call_resume_and_inference_semantic_controls(self):
        def wrong_target(obs):
            obs["commands"][0]["steps"][0]["target"] = 0.0
        def wrong_update(obs):
            obs["commands"][0]["steps"][0]["after_parameters"]["weight"] += 0.125
        def missing(obs):
            obs["commands"][0]["steps"].pop()
        def reordered(obs):
            rows = obs["commands"][0]["steps"]
            rows[0], rows[1] = rows[1], rows[0]
        def wrong_resume(obs):
            obs["commands"][3]["steps"][0]["before_parameters"]["weight"] += 0.125
        for edit, marker in [(wrong_target, "full input/target"), (wrong_update, "full after_parameters.weight"),
                             (missing, "full call count"), (reordered, "full cursor"), (wrong_resume, "resume before_parameters.weight")]:
            with self.subTest(control=marker):
                self.refuse(self.changed(edit), marker)
        inference = json.loads(self.actual[4])
        inference["results"][0]["score"] += 0.125
        self.refuse(self.changed(inference=compact_bytes(inference)), "fresh frozen inference")

    def test_capture_substitution_and_each_byte_position_reject(self):
        self.refuse(self.changed(files=self.actual[3]), "receipt identity/status")
        files = dict(self.actual[1])
        receipt = json.loads(files["run_receipt.json"])
        receipt["context"]["platform"] += "-unrelated"
        receipt["context_sha256"] = sha(compact_bytes(receipt["context"]))
        files["run_receipt.json"] = compact_bytes(receipt)
        self.refuse(self.changed(files=files), "captured context")
        for name in CAPS:
            files = dict(self.actual[1])
            files[name] += b" "
            with self.subTest(member=name):
                with self.assertRaises(ValueError):
                    run_local_producer_output_check(compact_bytes(self.plan), capture=lambda _: self.changed(files=files))

    def test_bad_plans_refuse_before_capture_and_bounded_caps(self):
        for key, value in [("mode", "PUBLIC"), ("source_revision", "0" * 40), ("source_files", []), ("test_origins", [])]:
            plan = copy.deepcopy(self.plan)
            plan[key] = value
            calls = []
            with self.subTest(field=key), self.assertRaises(ValueError):
                run_local_producer_output_check(compact_bytes(plan), capture=lambda _: calls.append(1))
            self.assertEqual(calls, [])
        for i, value in [(0, b" " * 1048577), (1, {str(i): b"x" for i in range(10000)}), (2, b"x" * 32769), (4, b"x" * 4097)]:
            result = list(self.actual)
            result[i] = value
            with self.subTest(slot=i), self.assertRaises(ValueError):
                run_local_producer_output_check(compact_bytes(self.plan), capture=lambda _: tuple(result))

    def test_fixed_argv_profile_and_nested_identity_order_reject(self):
        plan = copy.deepcopy(self.plan)
        plan["commands"][0]["argv"] = ["true"]
        changed = self.changed(lambda obs: obs["commands"][0].update(argv=["true"]))
        with self.subTest(control="redirected expected command"), self.assertRaises(ValueError):
            run_local_producer_output_check(compact_bytes(plan), capture=lambda _: changed)
        for field in ("tool", "source_files", "test_origins"):
            def edit(obs):
                if field == "tool":
                    obs[field] = dict(reversed(list(obs[field].items())))
                else:
                    obs[field][0] = dict(reversed(list(obs[field][0].items())))
            with self.subTest(control=field), self.assertRaises(ValueError):
                run_local_producer_output_check(compact_bytes(self.plan), capture=lambda _: self.changed(edit))

    def test_internally_rehashed_online_and_frozen_metric_drift_rejects(self):
        for field in ("training_curve", "test_metrics"):
            files, resumed = dict(self.actual[1]), dict(self.actual[3])
            for bundle in (files, resumed):
                receipt = json.loads(bundle["run_receipt.json"])
                if field == "training_curve":
                    receipt[field][0]["pre_update_metrics"]["mean_squared_error"] += 0.125
                else:
                    receipt[field]["accuracy"] = 0.5
                bundle["run_receipt.json"] = compact_bytes(receipt)
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "observed online metrics|frozen metrics"):
                run_local_producer_output_check(compact_bytes(self.plan), capture=lambda _: self.changed(files=files, resumed=resumed))

    def test_frozen_observation_records_and_test_event_are_closed(self):
        def projection_extra(obs):
            obs["commands"][4]["compilations"][0]["unreviewed"] = False
        def forward_identity(obs):
            obs["commands"][4]["forwards"][0]["model_id"] = "forged-model"
        def test_event_order(obs):
            obs["tests"][0] = dict(reversed(list(obs["tests"][0].items())))
        for edit in (projection_extra, forward_identity, test_event_order):
            with self.subTest(control=edit.__name__), self.assertRaises(ValueError):
                run_local_producer_output_check(compact_bytes(self.plan), capture=lambda _: self.changed(edit))

    def test_receipt_dataset_and_generator_identities_are_bound(self):
        for field in ("dataset_id", "generator_id"):
            files = dict(self.actual[1])
            receipt = json.loads(files["run_receipt.json"])
            receipt[field] = "unrelated-id"
            files["run_receipt.json"] = compact_bytes(receipt)
            with self.subTest(field=field), self.assertRaisesRegex(ValueError, "dataset/generator identity"):
                run_local_producer_output_check(compact_bytes(self.plan), capture=lambda _: self.changed(files=files))
