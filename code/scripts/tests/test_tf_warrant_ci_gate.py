"""Exercise NN63 against the actual registry, workflow, and required portfolio."""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path

from test_ci_metadata_consumer_split import (
    ENCODED_MODEL_OVERRIDE_STEPS,
    require_model_step_profile,
)
from test_torch_embedding_warrant_ci_gate import job

ROOT = Path(__file__).resolve().parents[3]
GATE = "torch-embedding-warrant-model"
PACKAGE = "code/packages/python/ml-framework-tf"
COMPILER = "${{ github.workspace }}/code/packages/typescript/warrant-compiler/dist/index.js"
STEPS = {
    "Validate TensorFlow embedding Warrant model": "node tools/validate_warrant.mjs",
    "Test TensorFlow Warrant model admission": (
        "node --experimental-test-coverage "
        "--test-coverage-include='**/tools/tf_model_contract.mjs' "
        "tests/test_warrant_model.mjs"
    ),
}
INPUTS = (
    f"{PACKAGE}/ml_framework_tf.warrant",
    f"{PACKAGE}/tools/validate_warrant.mjs",
    f"{PACKAGE}/tools/tf_model_contract.mjs",
    f"{PACKAGE}/tests/test_warrant_model.mjs",
    "code/specs/NN55-tensorflow-embedding-autograd.md",
    "code/specs/NN63-tensorflow-warrant-model-ci.md",
    "code/scripts/tests/test_tf_warrant_ci_gate.py",
    "code/scripts/tests/test_ci_metadata_consumer_split.py",
    "code/programs/go/build-tool/internal/cigates/tf_warrant_ci_test.go",
)


class TensorFlowWarrantCIGateTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.ci = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        cls.model_job = job(cls.ci, GATE)
        cls.registry = json.loads((ROOT / "code/specs/data/ci-gates.json").read_text())

    def model_step(self, name: str) -> str:
        marker = f"      - name: {name}\n"
        self.assertEqual(self.model_job.count(marker), 1, "consumed TF model step must be unique")
        following = self.model_job.split(marker, 1)[1]
        return following.split("\n      - name:", 1)[0]

    def test_selects_each_consumed_tf_input(self) -> None:
        paths = self.registry["gates"][GATE]["paths"]
        for path in INPUTS:
            with self.subTest(path=path):
                self.assertIn(path, paths)
        self.assertNotIn(f"{PACKAGE}/**", paths)
        self.assertEqual(
            self.registry["gates"][GATE]["packages"], ["typescript/warrant-compiler"]
        )

    def assert_tf_payloads(self) -> None:
        self.assertEqual(self.model_job.count("npm ci --ignore-scripts"), 1)
        self.assertEqual(self.model_job.count("run: npm run build"), 1)
        self.assertEqual(self.model_job.count("run: npm test"), 1)
        self.assertIn("node code/scripts/validate_torch_embedding_warrant.mjs", self.model_job)
        for name, command in STEPS.items():
            with self.subTest(step=name):
                source = self.model_step(name)
                self.assertIn(f"working-directory: {PACKAGE}", source)
                self.assertIn(f'run: {command} "{COMPILER}"', source)
                self.assertNotIn("continue-on-error:", source)
                self.assertNotIn("if:", source)
                self.assertNotIn("node --test ", source)
        self.assertNotIn("continue-on-error:", self.model_job)

    def test_tf_steps_reuse_one_compiler_and_explicit_absolute_input(self) -> None:
        self.assert_tf_payloads()

    def test_guard_is_in_the_actual_required_metadata_portfolio(self) -> None:
        metadata = self.ci.split(
            "      - name: Verify repo-wide metadata contracts\n", 1
        )[1].split("\n      - name:", 1)[0]
        invocation = (
            "python3 -m unittest discover -s code/scripts/tests "
            "-p 'test_tf_warrant_ci_gate.py'"
        )
        self.assertIn("\n          " + invocation + "\n", metadata)
        self.assertNotIn("continue-on-error:", metadata)

    def test_stdlib_preflight_has_an_exact_unconditional_pinned_bootstrap(self) -> None:
        self.assert_tf_payloads()
        self.assertEqual(self.model_job.count("uses: actions/setup-python@"), 1)
        # Check the actual named block, not unrelated action/version substrings.
        self.assertEqual(self.model_step("Set up Python for model CI binding").rstrip(),
                         "        uses: actions/setup-python@5fda3b95a4ea91299a34e894583c3862153e4b97 # v7.0.0\n"
                         "        with:\n          python-version: '3.13.17'")
        self.assertEqual(self.model_step("Verify TensorFlow model CI binding").rstrip(),
                         "        working-directory: .\n"
                         "        run: python3 -S code/scripts/tests/test_tf_warrant_ci_gate.py")
        self.assertLess(self.model_job.index("      - name: Set up Python for model CI binding\n"),
                        self.model_job.index("      - name: Verify TensorFlow model CI binding\n"))
        self.assertLess(self.model_job.index("      - name: Verify TensorFlow model CI binding\n"),
                        self.model_job.index("      - name: Install Warrant compiler dependencies\n"))
        require_model_step_profile(self.model_job)

    def test_encoded_model_action_overrides_are_rejected(self) -> None:
        original = self.model_job
        marker = "      - name: Verify TensorFlow model CI binding\n"
        for extra in ENCODED_MODEL_OVERRIDE_STEPS:
            with self.subTest(override=extra):
                self.model_job = original.replace(marker, extra + marker)
                try:
                    with self.assertRaises(AssertionError):
                        self.test_stdlib_preflight_has_an_exact_unconditional_pinned_bootstrap()
                finally:
                    self.model_job = original

    def test_canonical_normalization_helper_composes_with_tf_preflight(self) -> None:
        original = self.model_job
        marker = "      - name: Verify TensorFlow model CI binding\n"
        helper = "      - name: Test normalization model helper admission\n        env:\n          NN60_WARRANT_COMPILER: ${{ github.workspace }}/code/packages/typescript/warrant-compiler/dist/index.js\n        run: node --test --experimental-test-coverage --test-coverage-include='**/normalization_model_contract.mjs' code/packages/python/ml-framework-torch/tools/test_normalization_contract.mjs\n"
        self.model_job = original if "      - name: Test normalization model helper admission\n" in original else original.replace(marker, helper + marker)
        try:
            self.test_stdlib_preflight_has_an_exact_unconditional_pinned_bootstrap()
        finally:
            self.model_job = original

    def test_independent_metadata_consumer_guard_is_also_required(self) -> None:
        contracts = job(self.ci, "contracts")
        marker = "      - name: Verify repo-wide metadata contracts\n"
        self.assertEqual(contracts.count(marker), 1)
        metadata = contracts.split(marker, 1)[1].split("\n      - name:", 1)[0]
        header, commands = metadata.split("        run: |\n", 1)
        self.assertEqual(
            header,
            "        id: metadata-contracts\n"
            "        if: needs.detect.outputs.contracts_required == 'true'\n"
            "        env:\n"
            "          BENCHMARK_CONTENT_DIFF_BASE: ${{ needs.detect.outputs.metadata_diff_base }}\n",
        )
        for filename in ("test_tf_warrant_ci_gate.py", "test_ci_metadata_consumer_split.py"):
            line = f"          python3 -m unittest discover -s code/scripts/tests -p '{filename}'"
            self.assertEqual(commands.splitlines().count(line), 1)
        self.assertNotRegex(commands, r"(?m)^\s*(?:if|case|while|until)\b")

    @unittest.skipUnless(shutil.which("bash"), "CI steps execute Bash")
    def test_actual_tf_step_shells_propagate_child_failure(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nn63-job-exit-") as temp:
            fake_node = Path(temp) / "node"
            fake_node.write_text('#!/bin/sh\nexit "$TF_CI_TEST_EXIT"\n')
            fake_node.chmod(0o700)
            for name in STEPS:
                source = self.model_step(name)
                self.assertIn("        run: ", source)
                shell = textwrap.dedent(source.split("        run: ", 1)[1]).strip()
                shell = shell.replace("${{ github.workspace }}", str(ROOT))
                for status in (0, 1, 2, 137, 143):
                    with self.subTest(step=name, status=status):
                        env = os.environ.copy()
                        env.update(PATH=temp + os.pathsep + env["PATH"], TF_CI_TEST_EXIT=str(status))
                        result = subprocess.run(
                            ["bash", "--noprofile", "--norc", "-e", "-o", "pipefail", "-c", shell],
                            cwd=ROOT / PACKAGE,
                            env=env,
                            capture_output=True,
                            text=True,
                            timeout=10,
                            check=False,
                        )
                        self.assertEqual(result.returncode, status, result.stdout + result.stderr)

    def test_existing_gate_output_and_always_rollup_are_preserved(self) -> None:
        self.assertIn("if: needs.detect.outputs.run_torch_embedding_warrant_model == 'true'", self.model_job)
        self.assertIn("node-version: '22.23.5'", self.model_job)
        rollup = job(self.ci, "ci-gate")
        self.assertIn(GATE, rollup.split("if: always()", 1)[0])
        self.assertIn("TORCH_EMBEDDING_WARRANT_MODEL_REQUIRED", rollup)
        self.assertIn("true:success|false:success|false:skipped", rollup)
        self.assertNotRegex(rollup, re.compile(r"if:.*!cancelled"))


if __name__ == "__main__":
    unittest.main()
