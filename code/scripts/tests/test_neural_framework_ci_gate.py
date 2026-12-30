"""Pin NN37's scheduling and execute the required roll-up's actual shell.

An optional green workflow is evidence for a human, but cannot prevent a merge.
The caller must own a dependency and inspect the selected job's real result.
These tests exercise that distinction without credentials or network access.
"""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
import textwrap
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
CI = ROOT / ".github/workflows/ci.yml"
REUSABLE = ROOT / ".github/workflows/neural-framework.yml"
GATE_ID = "neural-framework-conformance"
FLAG = "run_neural_framework_conformance"


def job(source: str, name: str) -> str:
    """Take one literal job block, never a similarly named comment/step."""
    return (
        source.split(f"\n  {name}:\n", 1)[1]
        .split("\n  #", 1)[0]
        .split("\n  ci-gate:", 1)[0]
    )


class NeuralFrameworkCIGateTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.ci = CI.read_text(encoding="utf-8")
        cls.reusable = REUSABLE.read_text(encoding="utf-8")
        cls.gate = json.loads(
            (ROOT / "code/specs/data/ci-gates.json").read_text(encoding="utf-8")
        )["gates"][GATE_ID]
        cls.rollup = job(cls.ci, "ci-gate")

    def test_registry_covers_native_and_nonpackage_inputs(self) -> None:
        self.assertEqual(self.gate["scope"], "job")
        self.assertEqual(
            set(self.gate["packages"]),
            {
                "python/neural-framework",
                "typescript/neural-framework",
                "python/matrix",
                "typescript/matrix",
                "rust/neural-framework",
                "rust/matrix",
                "rust/bounded-json",
                "go/neural-framework",
                "go/matrix",
                "ruby/neural-framework",
                "ruby/matrix",
                "c/neural-framework",
                "c/matrix",
                "c/float-math",
                "c/bounded-json",
                "c/iso-harness",
            },
        )
        paths = set(self.gate["paths"])
        for pattern in (
            "code/specs/fixtures/neural-framework-v1/**",
            "code/scripts/validate_neural_framework_*.py",
            "code/scripts/tests/test_neural_framework_*.py",
            "code/specs/data/ci-gates.json",
            ".github/workflows/ci.yml",
            ".github/workflows/neural-framework.yml",
            "code/packages/typescript/matrix-rust-napi/**",
            "code/packages/rust/Cargo.toml",
        ):
            self.assertIn(pattern, paths)
        for package in self.gate["packages"]:
            self.assertIn(f"code/packages/{package}/**", paths)
        self.assertNotIn("**", paths)

    def test_caller_and_rollup_own_the_verdict(self) -> None:
        caller = job(self.ci, GATE_ID)
        self.assertIn("needs: detect", caller)
        self.assertIn(f"if: needs.detect.outputs.{FLAG} == 'true'", caller)
        self.assertIn("uses: ./.github/workflows/neural-framework.yml", caller)
        self.assertIn(f"{FLAG}: ${{{{ steps.detect.outputs.{FLAG} }}}}", self.ci)
        self.assertIn(GATE_ID, self.rollup.split("if: always()", 1)[0])
        self.assertIn(
            f"NEURAL_FRAMEWORK_REQUIRED: ${{{{ needs.detect.outputs.{FLAG} }}}}",
            self.rollup,
        )
        self.assertIn(
            "NEURAL_FRAMEWORK_RESULT: ${{ needs['neural-framework-conformance'].result }}",
            self.rollup,
        )
        self.assertEqual(self.rollup.count("if: always()"), 2)
        self.assertIn("current_head", self.rollup)
        self.assertIn("test_neural_framework_ci_gate.py", self.ci)

    def test_one_reusable_numerical_workflow(self) -> None:
        triggers = self.reusable.split("\npermissions:", 1)[0]
        self.assertIn("  workflow_call:", triggers)
        self.assertIn("  workflow_dispatch:", triggers)
        self.assertNotIn("  pull_request:", triggers)
        self.assertNotIn("  push:", triggers)
        for command in (
            "python tests/run_tests.py",
            "npm run build",
            "npm run test:coverage",
            "python code/scripts/validate_neural_framework_interchange.py",
            "cargo test -p neural-framework",
            "cargo build -p neural-framework --release --example xor",
            "test_neural_framework_interchange.py",
            "go mod tidy",
            "go vet ./...",
            "go test ./... -cover",
            "go test -race ./...",
            "go build ./...",
            "python ../../../scripts/validate_neural_framework_go.py",
            "test_neural_framework_go.py",
            "ruby scripts/build.rb",
            "python ../../../scripts/validate_neural_framework_ruby.py",
            "test_neural_framework_ruby.py",
            "sh tools/run.sh",
            "test_neural_framework_c.py",
            "--c-executable code/packages/c/neural-framework/_build/gcc-native-xor",
        ):
            self.assertIn(command, self.reusable)
        self.assertIn("working-directory: code/packages/go/matrix", self.reusable)
        self.assertIn(
            "working-directory: code/packages/go/neural-framework", self.reusable
        )
        self.assertIn("actions/setup-go@", self.reusable)
        # Ruby must come from ruby/setup-ruby pinned to a full 40-hex commit
        # SHA (never a movable tag). The exact SHA is Dependabot's to bump, so
        # the test pins the *shape* of the reference rather than one release.
        self.assertRegex(
            self.reusable, r"uses: ruby/setup-ruby@[0-9a-f]{40}(?![0-9a-zA-Z])"
        )
        self.assertIn(
            "working-directory: code/packages/ruby/neural-framework", self.reusable
        )
        self.assertIn("persist-credentials: false", self.reusable)
        self.assertIn(
            "working-directory: code/packages/c/neural-framework", self.reusable
        )
        self.assertIn('ISO_REQUIRE: "gcc clang"', self.reusable)
        self.assertIn('CI: "true"', self.reusable)
        self.assertNotIn("sparse-checkout:", self.reusable)
        self.assertNotIn("secrets: inherit", self.ci)

    @unittest.skipUnless(shutil.which("bash"), "roll-up uses Bash, available on CI")
    def test_actual_rollup_fails_closed(self) -> None:
        script = textwrap.dedent(self.rollup.split("        run: |\n", 1)[1])
        # Use a non-PR event to avoid the authenticated head read. The complete
        # production shell still evaluates all dependency results and exits.
        env = os.environ.copy()
        env.update(
            {
                name: "success"
                for name in re.findall(
                    r"^          ([A-Z_0-9]+_RESULT):", self.rollup, re.MULTILINE
                )
            }
        )
        env.update(
            EVENT_NAME="workflow_dispatch",
            CONTRACTS_REQUIRED="true",
            PR_SHARDED="false",
            WINDOWS_PR_SHARDED="false",
            ADJ_CONSUMER_REQUIRED="false",
            BUILD_TOOL_CONFORMANCE_REQUIRED="false",
            BUILD_TOOL_JAVA_REQUIRED="false",
            BUILD_TOOL_KOTLIN_REQUIRED="false",
            BUILD_TOOL_DART_REQUIRED="false",
            BUILD_TOOL_SOURCE_REGISTRY_REQUIRED="false",
            CONSUMER_VALIDATION_RESULT="skipped",
            GO_BUILD_TOOL_NATIVE_RESOLVER_REQUIRED="false",
            GO_BUILD_TOOL_NATIVE_RESOLVER_RESULT="skipped",
            TORCH_EMBEDDING_WARRANT_MODEL_REQUIRED="false",
            TORCH_EMBEDDING_WARRANT_MODEL_RESULT="skipped",
            SAFEX_PROFILE_REQUIRED="false",
            SAFEX_PROFILE_RESULT="skipped",
        )
        cases = [
            ("true", "success", True),
            ("false", "skipped", True),
            ("false", "success", True),
            ("true", "skipped", False),
            ("true", "failure", False),
            ("true", "cancelled", False),
            ("true", "", False),
            ("true", "pending", False),
            ("false", "failure", False),
            ("", "success", False),
            ("garbage", "success", False),
        ]
        for required, result, accepted in cases:
            with self.subTest(required=required, result=result):
                env.update(
                    NEURAL_FRAMEWORK_REQUIRED=required, NEURAL_FRAMEWORK_RESULT=result
                )
                completed = subprocess.run(  # nosec B603: fixed shell, checked-in script
                    [shutil.which("bash"), "--noprofile", "--norc", "-c", script],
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

        # Selected adaptive shards require a successful aggregate build, while
        # the ordinary build result retains its historical success/skip rules.
        build_cases = (
            ("false", "success", True),
            ("false", "skipped", True),
            ("false", "failure", False),
            ("true", "success", True),
            ("true", "failure", False),
            ("true", "cancelled", False),
            ("true", "skipped", False),
            ("true", "", False),
            ("true", "pending", False),
        )
        for pr_sharded, build_result, accepted in build_cases:
            with self.subTest(pr_sharded=pr_sharded, build=build_result):
                env.update(
                    PR_SHARDED=pr_sharded,
                    BUILD_RESULT=build_result,
                    NEURAL_FRAMEWORK_REQUIRED="false",
                    NEURAL_FRAMEWORK_RESULT="skipped",
                )
                completed = subprocess.run(  # nosec B603: fixed shell, checked-in script
                    [shutil.which("bash"), "--noprofile", "--norc", "-c", script],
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

        # A selected Windows split is held to the same rule on its own: every
        # Windows shard is part of the aggregate, so a failed, cancelled or
        # skipped shard must fail the gate even when Linux was not split.
        env.update(PR_SHARDED="false")
        for windows_sharded, build_result, accepted in build_cases:
            with self.subTest(windows_pr_sharded=windows_sharded, build=build_result):
                env.update(
                    WINDOWS_PR_SHARDED=windows_sharded,
                    BUILD_RESULT=build_result,
                    NEURAL_FRAMEWORK_REQUIRED="false",
                    NEURAL_FRAMEWORK_RESULT="skipped",
                )
                completed = subprocess.run(  # nosec B603: fixed shell, checked-in script
                    [shutil.which("bash"), "--noprofile", "--norc", "-c", script],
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

        # The production shell has no default: a missing detector output is
        # an unbound variable under `set -u`, never an implicit "false".
        missing = {key: value for key, value in env.items() if key != "WINDOWS_PR_SHARDED"}
        missing.update(BUILD_RESULT="success")
        completed = subprocess.run(  # nosec B603: fixed shell, checked-in script
            [shutil.which("bash"), "--noprofile", "--norc", "-c", script],
            env=missing,
            capture_output=True,
            text=True,
            check=False,
            timeout=10,
        )
        self.assertNotEqual(completed.returncode, 0, completed.stdout + completed.stderr)
        self.assertIn("WINDOWS_PR_SHARDED", completed.stderr)

    @unittest.skipUnless(shutil.which("bash"), "roll-up uses Bash, available on CI")
    def test_actual_rollup_requires_selected_safex_profile(self) -> None:
        script = textwrap.dedent(self.rollup.split("        run: |\n", 1)[1])
        env = os.environ.copy()
        env.update(
            {
                name: "success"
                for name in re.findall(
                    r"^          ([A-Z_0-9]+_RESULT):", self.rollup, re.MULTILINE
                )
            }
        )
        env.update(
            EVENT_NAME="workflow_dispatch",
            CONTRACTS_REQUIRED="true",
            NEURAL_FRAMEWORK_REQUIRED="false",
            NEURAL_FRAMEWORK_RESULT="skipped",
            GO_BUILD_TOOL_NATIVE_RESOLVER_REQUIRED="false",
            GO_BUILD_TOOL_NATIVE_RESOLVER_RESULT="skipped",
            TORCH_EMBEDDING_WARRANT_MODEL_REQUIRED="false",
            TORCH_EMBEDDING_WARRANT_MODEL_RESULT="skipped",
            SAFEX_PROFILE_REQUIRED="false",
            SAFEX_PROFILE_RESULT="skipped",
            PR_SHARDED="false",
            WINDOWS_PR_SHARDED="false",
            ADJ_CONSUMER_REQUIRED="false",
            BUILD_TOOL_CONFORMANCE_REQUIRED="false",
            BUILD_TOOL_JAVA_REQUIRED="false",
            BUILD_TOOL_KOTLIN_REQUIRED="false",
            BUILD_TOOL_DART_REQUIRED="false",
            BUILD_TOOL_SOURCE_REGISTRY_REQUIRED="false",
            CONSUMER_VALIDATION_RESULT="skipped",
        )
        cases = (
            ("true", "success", True),
            ("false", "success", True),
            ("false", "skipped", True),
            ("true", "skipped", False),
            ("true", "failure", False),
            ("true", "cancelled", False),
            ("true", "", False),
            ("false", "failure", False),
            ("", "success", False),
            ("malformed", "success", False),
        )
        for required, result, accepted in cases:
            with self.subTest(required=required, result=result):
                env.update(
                    SAFEX_PROFILE_REQUIRED=required, SAFEX_PROFILE_RESULT=result
                )
                completed = subprocess.run(
                    [shutil.which("bash"), "--noprofile", "--norc", "-c", script],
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

        missing_required = env.copy()
        missing_required.pop("SAFEX_PROFILE_REQUIRED")
        completed = subprocess.run(
            [shutil.which("bash"), "--noprofile", "--norc", "-c", script],
            env=missing_required,
            capture_output=True,
            text=True,
            check=False,
            timeout=10,
        )
        self.assertNotEqual(completed.returncode, 0)

        missing_result = env.copy()
        missing_result.pop("SAFEX_PROFILE_RESULT")
        completed = subprocess.run(
            [shutil.which("bash"), "--noprofile", "--norc", "-c", script],
            env=missing_result,
            capture_output=True,
            text=True,
            check=False,
            timeout=10,
        )
        self.assertNotEqual(completed.returncode, 0)

    @unittest.skipUnless(shutil.which("bash"), "roll-up uses Bash, available on CI")
    def test_actual_rollup_requires_selected_metadata_consumers(self) -> None:
        script = textwrap.dedent(self.rollup.split("        run: |\n", 1)[1])
        env = os.environ.copy()
        env.update(
            {
                name: "success"
                for name in re.findall(
                    r"^          ([A-Z_0-9]+_RESULT):", self.rollup, re.MULTILINE
                )
            }
        )
        env.update(
            EVENT_NAME="workflow_dispatch",
            CONTRACTS_REQUIRED="true",
            NEURAL_FRAMEWORK_REQUIRED="false",
            NEURAL_FRAMEWORK_RESULT="skipped",
            GO_BUILD_TOOL_NATIVE_RESOLVER_REQUIRED="false",
            GO_BUILD_TOOL_NATIVE_RESOLVER_RESULT="skipped",
            TORCH_EMBEDDING_WARRANT_MODEL_REQUIRED="false",
            TORCH_EMBEDDING_WARRANT_MODEL_RESULT="skipped",
            SAFEX_PROFILE_REQUIRED="false",
            SAFEX_PROFILE_RESULT="skipped",
            PR_SHARDED="false",
            WINDOWS_PR_SHARDED="false",
        )
        scope_cases = (
            ("true", "success", "success", True),
            ("false", "success", "skipped", True),
            ("true", "success", "skipped", False),
            ("true", "success", "cancelled", False),
            ("true", "failure", "success", False),
            ("false", "failure", "skipped", False),
            ("false", "success", "success", False),
            ("", "success", "skipped", False),
        )
        for required, job_result, metadata_result, accepted in scope_cases:
            with self.subTest(
                contracts_required=required,
                contracts_result=job_result,
                metadata_result=metadata_result,
            ):
                completed = subprocess.run(
                    ["bash", "-euo", "pipefail", "-c", script],
                    env={
                        **env,
                        "ADJ_CONSUMER_REQUIRED": "false",
                        "BUILD_TOOL_CONFORMANCE_REQUIRED": "false",
                        "BUILD_TOOL_JAVA_REQUIRED": "false",
                        "BUILD_TOOL_KOTLIN_REQUIRED": "false",
                        "BUILD_TOOL_DART_REQUIRED": "false",
                        "BUILD_TOOL_SOURCE_REGISTRY_REQUIRED": "false",
                        "CONSUMER_VALIDATION_RESULT": "skipped",
                        "CONTRACTS_REQUIRED": required,
                        "CONTRACTS_RESULT": job_result,
                        "METADATA_CONTRACTS_RESULT": metadata_result,
                    },
                    capture_output=True,
                    text=True,
                    timeout=10,
                    check=False,
                )
                self.assertEqual(
                    completed.returncode == 0, accepted, completed.stdout + completed.stderr
                )
        # (adj, conformance, Java, Kotlin, Dart, source registry, result, accepted)
        cases = [
            ("false", "false", "false", "false", "false", "false", "skipped", True),
            ("true", "false", "false", "false", "false", "false", "success", True),
            ("false", "true", "false", "false", "false", "false", "success", True),
            ("true", "true", "false", "false", "false", "false", "success", True),
            ("true", "false", "false", "false", "false", "false", "skipped", False),
            ("false", "true", "false", "false", "false", "false", "failure", False),
            ("false", "false", "false", "false", "false", "false", "success", False),
            ("true", "true", "false", "false", "false", "false", "cancelled", False),
            ("true", "false", "false", "false", "false", "false", "", False),
            ("", "false", "false", "false", "false", "false", "skipped", False),
            ("false", "malformed", "false", "false", "false", "false", "skipped", False),
            # A content-only PR selects just the source-registry step.
            ("false", "false", "false", "false", "false", "true", "success", True),
            ("false", "false", "false", "false", "false", "true", "skipped", False),
            ("false", "false", "false", "false", "false", "true", "failure", False),
            ("false", "false", "false", "false", "false", "", "skipped", False),
            ("false", "false", "false", "false", "false", "malformed", "skipped", False),
        ]
        for selector_index in (2, 3, 4):
            for result, accepted in (("success", True), ("skipped", False), ("failure", False)):
                selected = ["false"] * 8
                selected[selector_index] = "true"
                selected[6], selected[7] = result, accepted
                cases.append(tuple(selected))
            malformed = ["false"] * 8
            malformed[selector_index] = "malformed"
            malformed[6], malformed[7] = "skipped", False
            cases.append(tuple(malformed))
        for adj_required, conformance_required, java_required, kotlin_required, dart_required, registry_required, consumer_result, accepted in cases:
            with self.subTest(
                adj=adj_required,
                conformance=conformance_required,
                java=java_required,
                kotlin=kotlin_required,
                dart=dart_required,
                registry=registry_required,
                result=consumer_result,
            ):
                env.update(
                    ADJ_CONSUMER_REQUIRED=adj_required,
                    BUILD_TOOL_CONFORMANCE_REQUIRED=conformance_required,
                    BUILD_TOOL_JAVA_REQUIRED=java_required,
                    BUILD_TOOL_KOTLIN_REQUIRED=kotlin_required,
                    BUILD_TOOL_DART_REQUIRED=dart_required,
                    BUILD_TOOL_SOURCE_REGISTRY_REQUIRED=registry_required,
                    CONSUMER_VALIDATION_RESULT=consumer_result,
                )
                completed = subprocess.run(
                    [shutil.which("bash"), "--noprofile", "--norc", "-c", script],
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

if __name__ == "__main__":
    unittest.main()
