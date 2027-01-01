"""Pin the Warrant model check to the required CI detect/job/roll-up path."""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
CI = ROOT / ".github/workflows/ci.yml"
GATE_ID = "torch-embedding-warrant-model"
FLAG = "run_torch_embedding_warrant_model"
REQUIRED = "TORCH_EMBEDDING_WARRANT_MODEL_REQUIRED"
RESULT = "TORCH_EMBEDDING_WARRANT_MODEL_RESULT"


def job(source: str, name: str) -> str:
    return source.split(f"\n  {name}:\n", 1)[1].split("\n  #", 1)[0]


class TorchEmbeddingWarrantCIGateTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.ci = CI.read_text(encoding="utf-8")
        cls.detect_check = cls.ci.split(
            "      - name: Verify CI gate verdicts were emitted\n", 1
        )[1].split("\n      - name:", 1)[0]
        cls.registry = json.loads(
            (ROOT / "code/specs/data/ci-gates.json").read_text(encoding="utf-8")
        )

    def test_normalization_guard_runs_without_unapproved_yaml(self) -> None:
        code = """import sys, unittest
class DenyYaml:
    def find_spec(self, fullname, path=None, target=None):
        if fullname == 'yaml' or fullname.startswith('yaml.'):
            raise ImportError('unapproved yaml dependency denied')
sys.meta_path.insert(0, DenyYaml())
suite = unittest.defaultTestLoader.discover('code/scripts/tests', pattern='test_normalization_warrant_ci_gate.py')
result = unittest.TextTestRunner().run(suite)
raise SystemExit(not result.wasSuccessful())
"""
        result = subprocess.run([sys.executable, '-S', '-c', code], cwd=ROOT,
                                capture_output=True, text=True, check=False, timeout=30)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_normalization_guard_keeps_approved_python_bootstrap(self) -> None:
        contracts = job(self.ci, "contracts")
        marker = "      - name: Install Python contract dependencies\n"
        self.assertEqual(contracts.count(marker), 1, "bootstrap needs its unique canonical name")
        dependency_step = contracts.split(
            marker, 1
        )[1].split("\n      - name:", 1)[0]
        # Whitelist the entire logical mapping, including fields after run.
        # Ignore only whole-line comments/blank lines between named steps;
        # quoted/encoded keys, aliases, merges and duplicates remain visible.
        logical_lines = [line for line in (marker + dependency_step).splitlines()
                         if line.strip() and not line.lstrip().startswith("#")]
        self.assertEqual(
            logical_lines,
            [marker.rstrip("\n"),
             ("        if: needs.detect.outputs.contracts_required == 'true' || "
              "needs.detect.outputs.run_contracts_capability_cage == 'true'"),
             ("        run: python3 -m pip install --disable-pip-version-check --quiet "
              "jsonschema==4.26.0")],
            "bootstrap accepts only its canonical name and plain pinned run command",
        )
        self.assertLess(contracts.index("Install Python contract dependencies"),
                        contracts.index("Verify repo-wide metadata contracts"))

    def test_normalization_dependency_oracle_rejects_masked_bootstrap(self) -> None:
        original = self.ci
        command = "run: python3 -m pip install --disable-pip-version-check --quiet jsonschema==4.26.0"
        self.ci = original.replace(command, command + " || true")
        try:
            with self.assertRaises(AssertionError):
                self.test_normalization_guard_keeps_approved_python_bootstrap()
        finally:
            self.ci = original

    def test_dependency_header_oracle_rejects_unsupported_mapping_forms(self) -> None:
        # These bounded YAML inputs preserve the canonical run command. The
        # registered observer must reject extra fields, not merely one spelling.
        original = self.ci
        marker = "      - name: Install Python contract dependencies\n"
        fields = (
            '        "if": false\n',
            '        "continue-on-error": true\n',
            r'        "\x69f": false' + '\n',
            r'        "\u0069f": false' + '\n',
            r'        "\x63ontinue-on-error": true' + '\n',
            '        <<: {if: false}\n',
            '        env: &bootstrap_condition {if: false}\n        <<: *bootstrap_condition\n',
            '        "if": true\n        "if": false\n',
            '        timeout-minutes: 1\n',
        )
        for field in fields:
            for position in ('before', 'after'):
                with self.subTest(field=field, position=position):
                    if position == 'before':
                        self.ci = original.replace(marker, marker + field)
                    else:
                        command = "        run: python3 -m pip install --disable-pip-version-check --quiet jsonschema==4.26.0\n"
                        self.ci = original.replace(command, command + field)
                    try:
                        with self.assertRaises(AssertionError):
                            self.test_normalization_guard_keeps_approved_python_bootstrap()
                    finally:
                        self.ci = original

    def test_normalization_guard_runs_on_required_metadata_path(self) -> None:
        contracts = job(self.ci, "contracts")
        metadata = contracts.split("      - name: Verify repo-wide metadata contracts\n", 1)[1]
        metadata = metadata.split("\n      - name:", 1)[0]
        self.assertTrue(metadata.startswith(
            "        id: metadata-contracts\n"
            "        if: needs.detect.outputs.contracts_required == 'true'\n"
            "        env:\n"
            "          BENCHMARK_CONTENT_DIFF_BASE: ${{ needs.detect.outputs.metadata_diff_base }}\n"
        ))
        self.assertNotIn("continue-on-error", metadata)
        self.assertIn("          python3 code/scripts/portfolio_checks.py\n", metadata)
        registration = json.loads(
            (ROOT / "code/scripts/portfolio_checks.d/normalization-warrant-ci.json").read_text()
        )
        self.assertEqual(registration["commands"], [[
            "-m", "unittest", "discover", "-s", "code/scripts/tests", "-p",
            "test_normalization_warrant_ci_gate.py",
        ]])

    def test_registry_selects_model_and_validator_inputs(self) -> None:
        gate = self.registry["gates"].get(GATE_ID)
        self.assertIsNotNone(gate, "model gate is missing from the production registry")
        assert gate is not None
        self.assertEqual(gate["scope"], "job")
        self.assertEqual(gate["packages"], ["typescript/warrant-compiler"])
        paths = set(gate["paths"])
        for path in (
            "code/packages/python/ml-framework-torch/**/*.warrant",
            "code/specs/NN54-torch-embedding-bounded-warrant.md",
            "code/specs/NN57-torch-embedding-warrant-model-ci-gate.md",
            "code/specs/ct-compare.warrant",
            "code/specs/fixtures/warrant-syntax-v1/cases.json",
            "code/packages/typescript/tsconfig.base.json",
            "code/scripts/validate_torch_embedding_warrant.mjs",
            "code/scripts/tests/test_torch_embedding_warrant_ci_gate.py",
            "code/scripts/tests/test_ci_metadata_consumer_split.py",
            "code/programs/go/build-tool/internal/cigates/torch_embedding_warrant_test.go",
            "code/specs/data/ci-gates.json",
            ".github/workflows/ci.yml",
        ):
            self.assertIn(path, paths)
        self.assertNotIn("**", paths)

    def test_detect_guards_the_plan_against_its_emitted_output(self) -> None:
        self.assertIn(f"{FLAG}: ${{{{ steps.detect.outputs.{FLAG} }}}}", self.ci)
        self.assertIn(f"TORCH_EMBEDDING_WARRANT_MODEL_OUTPUT: ${{{{ steps.detect.outputs.{FLAG} }}}}", self.ci)
        detect_guard = self.ci.split("      - name: Verify CI gate verdicts were emitted\n", 1)[1].split("\n      - name:", 1)[0]
        self.assertIn('model_gate = "torch-embedding-warrant-model"', detect_guard)
        self.assertIn("type(model_verdict) is not bool", detect_guard)
        self.assertIn("emitted_model != str(model_verdict).lower()", detect_guard)

    def test_detect_rejects_missing_or_malformed_model_verdicts(self) -> None:
        shell = textwrap.dedent(self.detect_check.split("        run: |\n", 1)[1])
        script = shell.split("python3 - <<'PY'\n", 1)[1].split("\nPY", 1)[0]
        with tempfile.TemporaryDirectory(prefix="nn57-detect-guard-") as temp:
            root = Path(temp)
            registry_dir = root / "code/specs/data"
            registry_dir.mkdir(parents=True)
            registry_bytes = (ROOT / "code/specs/data/ci-gates.json").read_bytes()
            (registry_dir / "ci-gates.json").write_bytes(registry_bytes)
            registry_ids = list(self.registry["gates"])
            cases = (
                ("valid true", "present", True, "true", True),
                ("valid false", "present", False, "false", True),
                ("missing key", "missing", None, "", False),
                ("null verdict", "present", None, "false", False),
                ("string verdict", "present", "true", "true", False),
                ("numeric verdict", "present", 1, "true", False),
                ("missing output", "present", True, "", False),
                ("mismatched output", "present", False, "true", False),
            )
            for label, presence, value, emitted, accepted in cases:
                with self.subTest(case=label):
                    verdicts: dict[str, object] = {gate_id: False for gate_id in registry_ids}
                    if presence == "missing":
                        verdicts.pop(GATE_ID)
                    else:
                        verdicts[GATE_ID] = value
                    (root / "build-plan.json").write_text(
                        json.dumps({"ci_jobs": verdicts}), encoding="utf-8"
                    )
                    env = os.environ.copy()
                    env["GO_BUILD_TOOL_NATIVE_RESOLVER_OUTPUT"] = "false"
                    env["SAFEX_RUST_QUALIFICATION_OUTPUT"] = "false"
                    # The workflow now validates each build-tool port output
                    # against its boolean plan verdict. These gates remain
                    # false in this fixture, so provide their emitted values.
                    env["BUILD_TOOL_JAVA_OUTPUT"] = "false"
                    env["BUILD_TOOL_KOTLIN_OUTPUT"] = "false"
                    env["BUILD_TOOL_DART_OUTPUT"] = "false"
                    env["TORCH_EMBEDDING_WARRANT_MODEL_OUTPUT"] = emitted
                    completed = subprocess.run(
                        [os.sys.executable, "-c", script],
                        cwd=root,
                        env=env,
                        capture_output=True,
                        text=True,
                        check=False,
                        timeout=10,
                    )
                    self.assertEqual(
                        completed.returncode == 0,
                        accepted,
                        completed.stdout + completed.stderr,
                    )

            # The build-tool port outputs are part of the same exact-plan
            # guard. Each false plan verdict must reject a stale true output.
            for variable in (
                "BUILD_TOOL_JAVA_OUTPUT",
                "BUILD_TOOL_KOTLIN_OUTPUT",
                "BUILD_TOOL_DART_OUTPUT",
            ):
                with self.subTest(port_output=variable):
                    (root / "build-plan.json").write_text(
                        json.dumps({"ci_jobs": {gate_id: False for gate_id in registry_ids}}),
                        encoding="utf-8",
                    )
                    env = os.environ.copy()
                    env.update(
                        GO_BUILD_TOOL_NATIVE_RESOLVER_OUTPUT="false",
                        SAFEX_RUST_QUALIFICATION_OUTPUT="false",
                        TORCH_EMBEDDING_WARRANT_MODEL_OUTPUT="false",
                        BUILD_TOOL_JAVA_OUTPUT="false",
                        BUILD_TOOL_KOTLIN_OUTPUT="false",
                        BUILD_TOOL_DART_OUTPUT="false",
                    )
                    env[variable] = "true"
                    completed = subprocess.run(
                        [os.sys.executable, "-c", script],
                        cwd=root,
                        env=env,
                        capture_output=True,
                        text=True,
                        check=False,
                        timeout=10,
                    )
                    self.assertNotEqual(completed.returncode, 0, completed.stdout + completed.stderr)

    def test_one_selected_node_job_and_required_rollup_dependency(self) -> None:
        caller = job(self.ci, GATE_ID)
        rollup = job(self.ci, "ci-gate")
        self.assertIn("needs: detect", caller)
        self.assertIn(f"if: needs.detect.outputs.{FLAG} == 'true'", caller)
        self.assertIn("actions/setup-node@v7", caller)
        self.assertIn("node-version: '22.23.5'", caller)
        self.assertIn("npm ci --ignore-scripts", caller)
        self.assertIn("npm run build", caller)
        self.assertIn("npm test", caller)
        self.assertIn("node code/scripts/validate_torch_embedding_warrant.mjs", caller)
        self.assertNotIn("continue-on-error", caller)
        # Admit our own literal payload, not a substring in another step or a
        # command whose shell suffix turns validator failure into success.
        # Other model steps may share this job and its one current compiler.
        marker = "      - name: Validate Torch embedding Warrant model\n"
        self.assertEqual(caller.count(marker), 1, "Torch payload must be unique")
        payload = caller.split(marker, 1)[1].split("\n      - name:", 1)[0]
        self.assertEqual(
            payload.strip(),
            "working-directory: .\n        run: node code/scripts/validate_torch_embedding_warrant.mjs",
            "Torch payload must be unconditional, root-scoped and failure-propagating",
        )
        self.assertIn(GATE_ID, rollup.split("if: always()", 1)[0])
        self.assertIn(f"{REQUIRED}: ${{{{ needs.detect.outputs.{FLAG} }}}}", rollup)
        self.assertIn(f"{RESULT}: ${{{{ needs['{GATE_ID}'].result }}}}", rollup)
        self.assertIn(f"case \"${REQUIRED}:${RESULT}\" in", rollup)

    def test_own_payload_oracle_allows_additional_model_steps(self) -> None:
        original = self.ci
        command = "        run: node code/scripts/validate_torch_embedding_warrant.mjs\n"
        self.ci = original.replace(
            command, command + "      - name: Additional independent model\n        run: node another-model.mjs\n"
        )
        try:
            self.test_one_selected_node_job_and_required_rollup_dependency()
        finally:
            self.ci = original

    @unittest.skipUnless(shutil.which("bash"), "roll-up uses Bash on CI")
    def test_payload_oracle_rejects_skipped_or_masked_validator(self) -> None:
        # Exercise the existing production-job oracle on real workflow edits,
        # rather than treating a missing helper/import as a regression failure.
        original = self.ci
        marker = "      - name: Validate Torch embedding Warrant model\n"
        command = "        run: node code/scripts/validate_torch_embedding_warrant.mjs"
        for label, altered in (
            ("conditional", original.replace(marker, marker + "        if: false\n")),
            ("masked exit", original.replace(command, command + " || true")),
            ("wrong directory", original.replace(marker, marker + "        working-directory: code\n")),
            ("missing payload", original.replace(marker, "      - name: Removed Torch payload\n")),
        ):
            with self.subTest(case=label):
                self.ci = altered
                try:
                    with self.assertRaises(AssertionError):
                        self.test_one_selected_node_job_and_required_rollup_dependency()
                finally:
                    self.ci = original

    @unittest.skipUnless(shutil.which("bash"), "model job executes Bash")
    def test_actual_payload_shell_propagates_exit_17_and_masking_is_detected(self) -> None:
        marker = "      - name: Validate Torch embedding Warrant model\n"
        source = job(self.ci, GATE_ID).split(marker, 1)[1].split("\n      - name:", 1)[0]
        shell = source.split("        run: ", 1)[1].strip()
        with tempfile.TemporaryDirectory(prefix="nn57-payload-exit-") as temp:
            node = Path(temp) / "node"
            node.write_text("#!/bin/sh\nexit 17\n", encoding="utf-8")
            node.chmod(0o700)
            env = os.environ.copy()
            env["PATH"] = temp + os.pathsep + env["PATH"]
            for script, expected in ((shell, 17), (shell + " || true", 0)):
                result = subprocess.run(
                    ["bash", "--noprofile", "--norc", "-e", "-o", "pipefail", "-c", script],
                    cwd=ROOT, env=env, capture_output=True, text=True, check=False, timeout=10,
                )
                self.assertEqual(result.returncode, expected, result.stdout + result.stderr)

    @unittest.skipUnless(shutil.which("bash"), "roll-up uses Bash on CI")
    def test_actual_rollup_fails_closed_for_selected_and_malformed_results(self) -> None:
        rollup = job(self.ci, "ci-gate")
        script = textwrap.dedent(rollup.split("        run: |\n", 1)[1])
        env = os.environ.copy()
        env.update(
            {
                name: "success"
                for name in re.findall(r"^          ([A-Z_0-9]+_RESULT):", rollup, re.MULTILINE)
            }
        )
        env.update(
            EVENT_NAME="workflow_dispatch",
            CONTRACTS_REQUIRED="true",
            PR_SHARDED="false",
            WINDOWS_PR_SHARDED="false",
            NEURAL_FRAMEWORK_REQUIRED="false",
            NEURAL_FRAMEWORK_RESULT="skipped",
            SAFEX_PROFILE_REQUIRED="false",
            SAFEX_PROFILE_RESULT="skipped",
            ADJ_CONSUMER_REQUIRED="false",
            BUILD_TOOL_CONFORMANCE_REQUIRED="false",
            BUILD_TOOL_JAVA_REQUIRED="false",
            BUILD_TOOL_KOTLIN_REQUIRED="false",
            BUILD_TOOL_DART_REQUIRED="false",
            BUILD_TOOL_SOURCE_REGISTRY_REQUIRED="false",
            CONSUMER_VALIDATION_RESULT="skipped",
            GO_BUILD_TOOL_NATIVE_RESOLVER_REQUIRED="false",
            GO_BUILD_TOOL_NATIVE_RESOLVER_RESULT="skipped",
        )
        cases = (
            ("true", "success", True),
            ("false", "skipped", True),
            ("false", "success", True),
            ("true", "failure", False),
            ("true", "cancelled", False),
            ("true", "skipped", False),
            ("true", "", False),
            ("true", "pending", False),
            ("true", "unknown", False),
            ("false", "failure", False),
            ("", "success", False),
            ("invalid", "skipped", False),
        )
        bash = shutil.which("bash")
        assert bash is not None
        for required, result, accepted in cases:
            with self.subTest(required=required, result=result):
                env[REQUIRED] = required
                env[RESULT] = result
                completed = subprocess.run(
                    [bash, "--noprofile", "--norc", "-c", script],
                    env=env,
                    capture_output=True,
                    text=True,
                    check=False,
                    timeout=10,
                )
                self.assertEqual(completed.returncode == 0, accepted, completed.stdout + completed.stderr)

    def test_required_job_and_rollup_consume_selector(self) -> None:
        self.assertIn(f"\n  {GATE_ID}:\n", self.ci, "required job is missing")
        caller = self.ci.split(f"\n  {GATE_ID}:\n", 1)[1].split("\n  #", 1)[0]
        rollup = self.ci.split("\n  ci-gate:\n", 1)[1]
        self.assertIn(f"{FLAG}: ${{{{ steps.detect.outputs.{FLAG} }}}}", self.ci)
        self.assertIn(f"if: needs.detect.outputs.{FLAG} == 'true'", caller)
        self.assertIn(GATE_ID, rollup.split("if: always()", 1)[0])
        self.assertIn(f"TORCH_EMBEDDING_WARRANT_MODEL_REQUIRED: ${{{{ needs.detect.outputs.{FLAG} }}}}", rollup)
        self.assertIn("TORCH_EMBEDDING_WARRANT_MODEL_RESULT", rollup)


if __name__ == "__main__":
    unittest.main()
