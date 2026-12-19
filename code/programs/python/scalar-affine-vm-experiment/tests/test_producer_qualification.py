"""Local admission tests: mechanical bytes and real CLI evidence stay separate."""

import copy
import hashlib
import json
import os
import random
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import test_public_cli as cli_tests
from test_release_descriptor import compact, fixture

from scalar_affine_vm_experiment.producer_qualification import run_local_command_check

ROOT = Path(__file__).resolve().parents[5]
TEST_PATH = "code/programs/python/scalar-affine-vm-experiment/tests/test_public_cli.py"
TEST_ID = "test_public_cli.PublicLifecycleCliTests.test_train_resume_and_offline_inference_match_independent_oracles"
sha = lambda data: hashlib.sha256(data).hexdigest()


def inputs():
    payloads, _ = fixture()
    source = [{"path": TEST_PATH, "sha256": sha((ROOT / TEST_PATH).read_bytes())}]
    tool = {"name": "python", "version": "fixture", "abi": "fixture", "platform": "fixture", "sha256": "b" * 64}
    command = {
        "command_id": "nn59-public-cli-qualification",
        "argv": ["-m", "unittest", "-v", TEST_ID],
        "cwd_id": "nn59-tests",
        "selected_tests": [TEST_ID],
        "test_origins": [{"test_id": TEST_ID, **source[0]}],
    }
    plan = {
        "format": "NN59-local-command-plan-v1",
        "mode": "LOCAL_DEVELOPMENT",
        "source_revision": "a" * 40,
        "source_files": source,
        "tool": tool,
        "command": command,
        "payloads": [{"name": name, "bytes": len(raw), "sha256": sha(raw)} for name, raw in sorted(payloads.items())],
    }
    return plan, payloads


def response(plan, *, ids=None, stdout=b"local output", stderr=b"local diagnostics"):
    ids = plan["command"]["selected_tests"] if ids is None else ids
    events = compact({"format": "NN59-local-test-events-v1", "collected_tests": ids, "tests": [{"id": name, "outcome": "pass"} for name in ids]})
    command = {
        "command_id": plan["command"]["command_id"],
        "tool_id": plan["tool"]["name"],
        "argv": plan["command"]["argv"],
        "cwd_id": plan["command"]["cwd_id"],
        "returncode": 0,
        "selected_tests": plan["command"]["selected_tests"],
        "executed_tests": ids,
        "stdout_sha256": sha(stdout),
        "stderr_sha256": sha(stderr),
        "observations_sha256": sha(events),
    }
    observation = {
        "format": "NN59-command-observation-v1",
        "source_revision": plan["source_revision"],
        "source_files": plan["source_files"],
        "tool": plan["tool"],
        "test_origins": plan["command"]["test_origins"],
        "command": command,
    }
    return compact(observation), stdout, stderr, events


class LocalProducerAdmissionTests(unittest.TestCase):
    def test_public_api_invokes_executor_and_never_promotes_mechanical_bytes(self):
        plan, payloads = inputs()
        before = copy.deepcopy((plan, payloads))
        calls = []

        def execute(raw):
            calls.append(raw)
            self.assertEqual(raw, compact(plan["command"]))
            return response(plan)

        raw_out = run_local_command_check(compact(plan), payloads, execute=execute)
        out = json.loads(raw_out)
        self.assertEqual(raw_out, compact(out))
        self.assertEqual(len(calls), 1)
        self.assertEqual(
            out,
            {
                "format": "NN59-local-command-admission-v1",
                "status": "LOCAL_DEVELOPMENT",
                "publishable": False,
                "producer_qualified": False,
                "descriptor_admitted": False,
                "evidence_commit": None,
                "source_revision": plan["source_revision"],
                "command_id": plan["command"]["command_id"],
                "payloads": plan["payloads"],
            },
        )
        self.assertEqual((plan, payloads), before)

    def test_nested_observation_records_keep_the_ordered_schema(self):
        plan, payloads = inputs()
        for field in ("source_files", "tool", "test_origins"):
            result = list(response(plan))
            observation = json.loads(result[0])
            if field == "tool":
                observation[field] = dict(reversed(list(observation[field].items())))
            else:
                observation[field][0] = dict(reversed(list(observation[field][0].items())))
            result[0] = compact(observation)
            with self.subTest(field=field), self.assertRaises(ValueError):
                run_local_command_check(compact(plan), payloads, execute=lambda raw, result=result: tuple(result))

    def reject(self, plan, payloads, result, marker):
        with self.assertRaises(ValueError) as context:
            run_local_command_check(compact(plan), payloads, execute=lambda raw: result)
        self.assertIn(marker, str(context.exception))

    def test_zero_redirect_source_tool_and_raw_digest_controls(self):
        plan, payloads = inputs()
        self.reject(plan, payloads, response(plan, ids=[]), "zero tests")
        for field, value, marker in (
            ("source_revision", "0" * 40, "source mismatch"),
            ("source_files", [], "source count"),
            ("test_origins", [], "origin cardinality"),
            ("tool", {"wrong": 1}, "record type"),
        ):
            result = list(response(plan))
            doc = json.loads(result[0])
            doc[field] = value
            result[0] = compact(doc)
            self.reject(plan, payloads, tuple(result), marker)
        for field, value, marker in (
            ("command_id", "other", "command/tool"),
            ("tool_id", "other", "command/tool"),
            ("argv", ["other"], "argv/cwd"),
            ("cwd_id", "redirected", "argv/cwd"),
            ("returncode", True, "exit status"),
            ("returncode", 1, "exit status"),
            ("selected_tests", [], "test IDs"),
            ("executed_tests", [], "test IDs"),
            ("stdout_sha256", "0" * 64, "digest mismatch"),
            ("stderr_sha256", "0" * 64, "digest mismatch"),
            ("observations_sha256", "0" * 64, "digest mismatch"),
        ):
            result = list(response(plan))
            doc = json.loads(result[0])
            doc["command"][field] = value
            result[0] = compact(doc)
            self.reject(plan, payloads, tuple(result), marker)
        for field in ("sha256", "version", "abi", "platform"):
            result = list(response(plan))
            doc = json.loads(result[0])
            doc["tool"][field] = "0" * 64 if field == "sha256" else "different"
            result[0] = compact(doc)
            self.reject(plan, payloads, tuple(result), "tool mismatch")
        result = list(response(plan))
        doc = json.loads(result[0])
        doc["test_origins"][0]["path"] = "redirected.py"
        result[0] = compact(doc)
        self.reject(plan, payloads, tuple(result), "redirected test origins")
        for field, value, marker in (
            ("format", "other", "event format"),
            ("collected_tests", [], "test count/identity"),
            ("tests", [{"id": TEST_ID, "outcome": "fail"}], "failed or redirected"),
            ("tests", [{"id": "redirected", "outcome": "pass"}], "failed or redirected"),
        ):
            result = list(response(plan))
            events = json.loads(result[3])
            events[field] = value
            result[3] = compact(events)
            doc = json.loads(result[0])
            doc["command"]["observations_sha256"] = sha(result[3])
            result[0] = compact(doc)
            self.reject(plan, payloads, tuple(result), marker)

    def test_plans_cannot_promote_or_redirect_the_unit(self):
        plan, payloads = inputs()
        for field, value in (
            ("mode", "MERGED_PRODUCER"),
            ("format", "release"),
            ("source_revision", "0" * 40),
            ("source_revision", None),
            ("source_files", []),
            ("tool", {}),
            ("payloads", []),
        ):
            changed = copy.deepcopy(plan)
            changed[field] = value
            calls = []
            with self.assertRaises(ValueError):
                run_local_command_check(compact(changed), payloads, execute=lambda raw, calls=calls: calls.append(raw))
            self.assertFalse(calls)
        for field, value in (("publishable", True), ("evidence_commit", "a" * 40), ("descriptor_admitted", True)):
            changed = copy.deepcopy(plan)
            changed[field] = value
            with self.assertRaises(ValueError):
                run_local_command_check(compact(changed), payloads, execute=lambda raw, changed=changed: response(changed))
        for field, value in (
            ("command_id", "anything"),
            ("cwd_id", "other"),
            ("argv", ["-c", "print(1)"]),
            ("selected_tests", []),
            ("selected_tests", [TEST_ID, TEST_ID]),
            ("selected_tests", ["unknown"]),
            ("test_origins", []),
        ):
            changed = copy.deepcopy(plan)
            changed["command"][field] = value
            with self.assertRaises(ValueError):
                run_local_command_check(compact(changed), payloads, execute=lambda raw, changed=changed: response(changed))

    def test_every_payload_position_mutation_and_omission_rejects_before_execution(self):
        plan, payloads = inputs()
        for name in payloads:
            for changed in ({key: raw for key, raw in payloads.items() if key != name}, {**payloads, name: payloads[name] + b" "}):
                calls = []
                with self.subTest(name=name), self.assertRaises(ValueError):
                    run_local_command_check(compact(plan), changed, execute=lambda raw, calls=calls: calls.append(raw))
                self.assertFalse(calls)
        for changed in (None, {}, {**payloads, "../escape": b"x"}, {**payloads, "graph.json": bytearray(b"{}")}, {**payloads, "graph.json": b"x" * 4097}):
            with self.assertRaises(ValueError):
                run_local_command_check(compact(plan), changed, execute=lambda raw: response(plan))
        one = {**payloads, "inference-input.json": b"0"}
        changed = copy.deepcopy(plan)
        changed["payloads"] = [{"name": n, "bytes": len(raw), "sha256": sha(raw)} for n, raw in sorted(one.items())]
        self.assertFalse(
            json.loads(run_local_command_check(compact(changed), one, execute=lambda raw, changed=changed: response(changed)))["producer_qualified"]
        )
        next(row for row in changed["payloads"] if row["name"] == "inference-input.json")["bytes"] = True
        with self.assertRaises(ValueError):
            run_local_command_check(compact(changed), one, execute=lambda raw, changed=changed: response(changed))

    def test_bounded_parser_executor_shapes_and_finite_property_controls(self):
        plan, payloads = inputs()
        raw = compact(plan)
        for bad in (
            None,
            bytearray(raw),
            b"x" * 65537,
            raw + b" ",
            b"null",
            b"[]",
            b'{"a":NaN}',
            b'{"a":1e400}',
            b'{"a":1,"a":2}',
            b"[" * 7 + b"]" * 7,
            b"\xff",
        ):
            with self.assertRaises(ValueError):
                run_local_command_check(bad, payloads, execute=lambda data: response(plan))
        with self.assertRaises(ValueError):
            run_local_command_check(raw, payloads, execute=None)
        for result in (
            None,
            [],
            (),
            (b"{}", b"", b"", b""),
            (b"x" * 65537, b"", b"", b""),
            (b"{}", b"x" * 262145, b"", b""),
            (b"{}", b"", b"", b"x" * 1048577),
        ):
            with self.assertRaises(ValueError):
                run_local_command_check(raw, payloads, execute=lambda data, result=result: result)
        rng = random.Random(590063)
        for _ in range(64):
            names = list(payloads)
            rng.shuffle(names)
            out = run_local_command_check(raw, {n: payloads[n] for n in names}, execute=lambda data: response(plan))
            self.assertEqual(json.loads(out)["status"], "LOCAL_DEVELOPMENT")
            data = bytearray(raw)
            data[rng.randrange(len(data))] = 255
            with self.assertRaises(ValueError):
                run_local_command_check(bytes(data), payloads, execute=lambda data: response(plan))

        def broken(_raw):
            raise RuntimeError("executor diagnostic")

        with self.assertRaisesRegex(RuntimeError, "executor diagnostic"):
            run_local_command_check(raw, payloads, execute=broken)

    @unittest.skipUnless(
        cli_tests.HAS_POSIX_PINNED_FILESYSTEM,
        "successful public CLI capture requires the POSIX pinned-directory adapter",
    )
    def test_actual_existing_cli_oracle_is_separate_from_payloads(self):
        revision = os.environ.get("NN59_LOCAL_SOURCE_REVISION")
        self.assertIsNotNone(revision, "controller must supply exact local source revision")
        self.assertRegex(revision, r"^[0-9a-f]{40}$")
        plan, payloads = inputs()
        plan["source_revision"] = revision
        plan["tool"] = {
            "name": "python",
            "version": ".".join(map(str, sys.version_info[:3])),
            "abi": sys.implementation.cache_tag,
            "platform": sys.platform,
            "sha256": sha(Path(sys.executable).read_bytes()),
        }
        paths = [
            ROOT / "code/programs/python/scalar-affine-vm-experiment/src",
            *(ROOT / "code/packages/python" / name / "src" for name in ("neural-graph-vm", "neural-network", "multi-directed-graph", "test-bootstrap")),
        ]
        environment = {"PATH": os.defpath, "PYTHONPATH": os.pathsep.join(map(str, paths)), "PYTHONNOUSERSITE": "1", "LC_ALL": "C"}
        observations = []

        def execute(raw, zero=False):
            command = json.loads(raw)
            argv = command["argv"]
            with tempfile.TemporaryDirectory(prefix="nn59-empty-suite-"):
                actual_argv = ["-c", "import unittest; unittest.TextTestRunner().run(unittest.TestSuite())"] if zero else argv
                process = subprocess.run(
                    [sys.executable, *actual_argv],
                    cwd=ROOT / "code/programs/python/scalar-affine-vm-experiment/tests",
                    env=environment,
                    capture_output=True,
                    timeout=60,
                    check=False,
                )
            self.assertEqual(process.returncode, 0, process.stderr.decode(errors="replace"))
            ids = re.findall(r"^\w+ \((test_public_cli\.PublicLifecycleCliTests\.\w+)\) \.\.\. ok$", process.stderr.decode(), re.MULTILINE)
            observations.append(
                {
                    "actual_argv": actual_argv,
                    "exit": process.returncode,
                    "executed": ids,
                    "stdout_hex": process.stdout.hex(),
                    "stderr_hex": process.stderr.hex(),
                    "scope": "LOCAL test command, not payload producer qualification",
                }
            )
            result = list(response(plan, ids=ids, stdout=process.stdout, stderr=process.stderr))
            doc = json.loads(result[0])
            doc["command"]["argv"] = actual_argv
            result[0] = compact(doc)
            return tuple(result)

        out = json.loads(run_local_command_check(compact(plan), payloads, execute=execute))
        self.assertEqual(observations[0]["executed"], [TEST_ID])
        self.assertFalse(out["publishable"])
        self.assertFalse(out["producer_qualified"])
        print(
            "NN59_LOCAL_COMMAND_OBSERVATIONS "
            + json.dumps(
                {"source_revision": revision, "tool": plan["tool"], "commands": observations, "mechanical_payloads_qualified_as_producer": False},
                sort_keys=True,
            )
        )

    def test_zero_test_observation_is_rejected_without_native_process(self):
        plan, payloads = inputs()
        calls = []

        def no_tests(_raw):
            calls.append(True)
            return response(plan, ids=[])

        with self.assertRaisesRegex(ValueError, "zero tests"):
            run_local_command_check(compact(plan), payloads, execute=no_tests)
        self.assertEqual(calls, [True])

    def test_oversized_inventory_rejects_with_bounded_admission_work(self):
        import tracemalloc

        plan, payloads = inputs()
        raw = compact(plan)
        # Warm parsing and fixed metadata. The caller map is outside tracing.
        run_local_command_check(raw, payloads, execute=lambda data: response(plan))
        huge = {str(index): b"x" for index in range(50_000)}
        calls = []
        tracemalloc.start()
        try:
            with self.assertRaisesRegex(ValueError, "exact ten payloads"):
                run_local_command_check(raw, huge, execute=lambda data: calls.append(data))
            _, peak = tracemalloc.get_traced_memory()
        finally:
            tracemalloc.stop()
        self.assertFalse(calls)
        self.assertLess(peak, 262_144)
