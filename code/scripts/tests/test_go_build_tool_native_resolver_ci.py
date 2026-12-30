"""Pin D199's native resolver selector and execute its required roll-up."""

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

ROOT = Path(__file__).resolve().parents[3]
CI = ROOT / ".github/workflows/ci.yml"
REGISTRY = ROOT / "code/specs/data/ci-gates.json"
GATE_ID = "go-build-tool-native-resolver"
FLAG = "run_go_build_tool_native_resolver"
REQUIRED = "GO_BUILD_TOOL_NATIVE_RESOLVER_REQUIRED"
RESULT = "GO_BUILD_TOOL_NATIVE_RESOLVER_RESULT"


def job(source: str, name: str) -> str:
    """Return one job block without accidentally matching a comment."""
    return source.split(f"\n  {name}:\n", 1)[1].split("\n  #", 1)[0]


class NativeGoResolverCIGateTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.ci = CI.read_text(encoding="utf-8")
        cls.registry = json.loads(REGISTRY.read_text(encoding="utf-8"))
        cls.gate = cls.registry["gates"][GATE_ID]
        cls.native_job = job(cls.ci, GATE_ID)
        cls.rollup = job(cls.ci, "ci-gate")
        cls.detect_check = cls.ci.split(
            "      - name: Verify CI gate verdicts were emitted\n", 1
        )[1].split("\n      - name:", 1)[0]

    def test_registry_is_narrow_and_covers_resolver_and_selector_inputs(self) -> None:
        self.assertEqual(self.gate["scope"], "job")
        self.assertEqual(self.gate["packages"], ["go/programs/build-tool"])
        paths = set(self.gate["paths"])
        for path in (
            "code/programs/go/build-tool/**",
            "code/scripts/tests/test_go_build_tool_native_resolver_ci.py",
            "code/specs/fixtures/build-tool-v1/cases/resolution-go-field-aware.json",
            "code/specs/ci-gate-registry.md",
            "code/specs/data/ci-gates.json",
            ".github/workflows/ci.yml",
        ):
            self.assertIn(path, paths)
        self.assertNotIn("code/programs/go/**", paths)
        self.assertNotIn("**", paths)

    def test_both_native_legs_run_the_pinned_read_only_resolver_suite(self) -> None:
        self.assertIn(f"if: needs.detect.outputs.{FLAG} == 'true'", self.native_job)
        self.assertIn("needs: detect", self.native_job)
        # Windows runs per change; the scarce macOS runner is used only by
        # the daily cross-OS full build.
        self.assertIn(
            "runner: ${{ fromJSON(needs.detect.outputs.cross_os_full == 'true' && "
            "'[\"macos-latest\", \"windows-2025\"]' || '[\"windows-2025\"]') }}",
            self.native_job,
        )
        self.assertIn("fail-fast: false", self.native_job)
        self.assertIn("timeout-minutes: 25", self.native_job)
        self.assertIn("GOFLAGS: -mod=readonly", self.native_job)
        self.assertIn("go-version: '1.26.1'", self.native_job)
        self.assertIn("go test -timeout=15m -count=1 ./internal/resolver -v", self.native_job)
        self.assertIn("contents: read", self.native_job)
        self.assertIn("persist-credentials: false", self.native_job)
        self.assertIn(
            "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1",
            self.native_job,
        )
        self.assertIn(
            "actions/setup-go@b7ad1dad31e06c5925ef5d2fc7ad053ef454303e",
            self.native_job,
        )
        self.assertNotIn("continue-on-error", self.native_job)
        self.assertNotIn("if: runner.os", self.native_job)

    def test_detect_output_is_checked_against_the_same_boolean_in_ci_jobs(self) -> None:
        self.assertIn(
            f"{FLAG}: ${{{{ steps.detect.outputs.{FLAG} }}}}",
            self.ci,
        )
        self.assertIn(
            "GO_BUILD_TOOL_NATIVE_RESOLVER_OUTPUT: "
            f"${{{{ steps.detect.outputs.{FLAG} }}}}",
            self.ci,
        )
        self.assertIn('native_gate = "go-build-tool-native-resolver"', self.detect_check)
        self.assertIn("type(native_verdict) is not bool", self.detect_check)
        self.assertIn("emitted != expected_output", self.detect_check)
        self.assertIn(
            f"{REQUIRED}: ${{{{ needs.detect.outputs.{FLAG} }}}}", self.rollup
        )
        self.assertIn(
            f"{RESULT}: ${{{{ needs['{GATE_ID}'].result }}}}", self.rollup
        )
        self.assertIn(GATE_ID, self.rollup.split("if: always()", 1)[0])
        self.assertIn("'CI gate'", self.rollup)
        self.assertIn("'CI push gate'", self.rollup)

    def test_detect_guard_rejects_missing_or_non_boolean_native_verdicts(self) -> None:
        shell = textwrap.dedent(self.detect_check.split("        run: |\n", 1)[1])
        script = shell.split("python3 - <<'PY'\n", 1)[1].split("\nPY", 1)[0]
        with tempfile.TemporaryDirectory(prefix="d199-detect-guard-") as temp:
            root = Path(temp)
            registry_dir = root / "code/specs/data"
            registry_dir.mkdir(parents=True)
            (registry_dir / "ci-gates.json").write_bytes(REGISTRY.read_bytes())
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
                    env["GO_BUILD_TOOL_NATIVE_RESOLVER_OUTPUT"] = emitted
                    env["BUILD_TOOL_JAVA_OUTPUT"] = "false"
                    env["BUILD_TOOL_KOTLIN_OUTPUT"] = "false"
                    env["BUILD_TOOL_DART_OUTPUT"] = "false"
                    env["TORCH_EMBEDDING_WARRANT_MODEL_OUTPUT"] = "false"
                    env["SAFEX_RUST_QUALIFICATION_OUTPUT"] = "false"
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

    @unittest.skipUnless(shutil.which("bash"), "roll-up uses Bash on CI")
    def test_actual_rollup_fails_closed_for_pr_and_push_contexts(self) -> None:
        script = textwrap.dedent(self.rollup.split("        run: |\n", 1)[1])
        env = os.environ.copy()
        for name in re.findall(r"^          ([A-Z_0-9]+_RESULT):", self.rollup, re.MULTILINE):
            env[name] = "success"
        env.update(
            EVENT_NAME="push",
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
            TORCH_EMBEDDING_WARRANT_MODEL_REQUIRED="false",
            TORCH_EMBEDDING_WARRANT_MODEL_RESULT="skipped",
        )
        cases = (
            ("true", "success", True),
            ("false", "skipped", True),
            ("true", "skipped", False),
            ("true", "failure", False),
            ("true", "cancelled", False),
            ("true", "abandoned", False),
            ("true", "", False),
            ("true", "pending", False),
            ("false", "success", False),
            ("false", "failure", False),
            ("", "success", False),
            ("garbage", "skipped", False),
        )
        bash = shutil.which("bash")
        assert bash is not None
        for event in ("push", "workflow_dispatch"):
            for required, result, accepted in cases:
                with self.subTest(event=event, required=required, result=result):
                    env.update(
                        EVENT_NAME=event,
                        **{REQUIRED: required, RESULT: result},
                    )
                    completed = subprocess.run(  # nosec B603: checked-in shell
                        [bash, "--noprofile", "--norc", "-c", script],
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

    @unittest.skipUnless(shutil.which("bash"), "roll-up uses Bash on CI")
    def test_pr_rollup_checks_native_result_after_validating_current_head(self) -> None:
        script = textwrap.dedent(self.rollup.split("        run: |\n", 1)[1])
        with tempfile.TemporaryDirectory(prefix="d199-gh-stub-") as temp:
            gh = Path(temp) / "gh"
            gh.write_text(
                "#!/bin/sh\n"
                "if [ \"${GH_TEST_FAIL:-false}\" = true ]; then exit 42; fi\n"
                "printf '%s\\n' \"${GH_TEST_HEAD:-}\"\n",
                encoding="utf-8",
            )
            gh.chmod(0o755)
            env = os.environ.copy()
            for name in re.findall(
                r"^          ([A-Z_0-9]+_RESULT):", self.rollup, re.MULTILINE
            ):
                env[name] = "success"
            env.update(
                EVENT_NAME="pull_request",
                FULL_BUILD="false",
                PR_SHARDED="false",
                WINDOWS_PR_SHARDED="false",
                REPOSITORY="example/repo",
                PR_NUMBER="123",
                EVENT_HEAD_SHA="a" * 40,
                CONTRACTS_REQUIRED="true",
                GH_TOKEN="test-token",
                PATH=f"{temp}{os.pathsep}{env['PATH']}",
                VOS_CORE_WINDOWS_REQUIRED="false",
                VOS_CORE_WINDOWS_PACKAGES="[]",
                VOS_CORE_WINDOWS_VALID="true",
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
                TORCH_EMBEDDING_WARRANT_MODEL_REQUIRED="false",
                TORCH_EMBEDDING_WARRANT_MODEL_RESULT="skipped",
                GO_BUILD_TOOL_NATIVE_RESOLVER_REQUIRED="true",
            )
            cases = (
                ("current head, native success", "a" * 40, "success", False, True),
                ("current head, selected skip", "a" * 40, "skipped", False, False),
                ("current head, selected cancellation", "a" * 40, "cancelled", False, False),
                ("superseded head", "b" * 40, "cancelled", False, True),
                ("head API failure", "", "success", True, False),
            )
            for label, current_head, result, api_failure, accepted in cases:
                with self.subTest(case=label):
                    env["GH_TEST_HEAD"] = current_head
                    env["GH_TEST_FAIL"] = "true" if api_failure else "false"
                    env[RESULT] = result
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
