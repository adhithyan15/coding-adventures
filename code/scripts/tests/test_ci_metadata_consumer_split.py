"""Pin the required, split metadata-consumer job in the real CI workflow."""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import textwrap
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
CI = ROOT / ".github/workflows/ci.yml"
ADJ_FLAG = "run_contracts_adj_stdlib"
CONFORMANCE_FLAG = "run_contracts_build_tool_conformance"
REGISTRY_FLAG = "run_contracts_build_tool_source_registry"


def job(source: str, name: str) -> str:
    """Return one job block by its exact two-space key."""
    start = source.index(f"\n  {name}:\n") + 1
    match = re.search(r"^  [a-z0-9][a-z0-9-]*:$", source[start + len(name) + 4 :], re.MULTILINE)
    end = start + len(name) + 4 + match.start() if match else len(source)
    return source[start:end]


def step(source: str, name: str) -> str:
    marker = f"      - name: {name}\n"
    start = source.index(marker)
    following = re.search(r"^      - name:", source[start + len(marker) :], re.MULTILINE)
    end = start + len(marker) + following.start() if following else len(source)
    return source[start:end]


def shell_block(step_source: str) -> str:
    marker = "        run: |\n"
    return textwrap.dedent(step_source.split(marker, 1)[1])


class MetadataConsumerSplitTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.ci = CI.read_text(encoding="utf-8")
        cls.consumer = job(cls.ci, "consumer-validation")
        cls.contracts = job(cls.ci, "contracts")
        cls.rollup = job(cls.ci, "ci-gate")

    def test_consumer_job_is_selected_with_a_read_only_sparse_checkout(self) -> None:
        self.assertIn("needs: detect", self.consumer)
        self.assertIn(
            f"if: needs.detect.outputs.{ADJ_FLAG} == 'true' || needs.detect.outputs.{CONFORMANCE_FLAG} == 'true' || needs.detect.outputs.{REGISTRY_FLAG} == 'true'",
            self.consumer,
        )
        self.assertIn("runs-on: ubuntu-latest", self.consumer)
        self.assertIn("permissions:\n      contents: read", self.consumer)
        checkout = step(self.consumer, "Checkout consumer inputs")
        self.assertIn("fetch-depth: 1", checkout)
        self.assertIn("sparse-checkout-cone-mode: false", checkout)
        self.assertIn("filter: blob:none", checkout)
        self.assertIn("!/code/learning/human-languages/", checkout)
        for path in (
            "/code/learning/human-languages/_fonts/",
            "/code/learning/human-languages/core/grammar-slots.json",
            "/code/learning/human-languages/data/generate_grammar_cells.py",
            "/code/learning/human-languages/spanish/grammar-cells.json",
        ):
            self.assertIn(path, checkout)

    def test_consumer_setup_is_pinned_and_does_not_add_cache_writers(self) -> None:
        for exact in (
            "go-version: '1.26.1'",
            "node-version: '22.23.5'",
            'version: "0.13.7"',
            "jsonschema==4.26.0",
            'toolchain: "1.100.0"',
            "java-version: '21'",
            "sdk: '3.12.2'",
            "cache: false",
            "package-manager-cache: false",
            "enable-cache: false",
            "cache-read-only: true",
        ):
            with self.subTest(setting=exact):
                self.assertIn(exact, self.consumer)
        self.assertIn("distribution: 'temurin'", self.consumer)
        self.assertNotIn("setup-python@", self.consumer)
        self.assertIn("needs.detect.outputs." + ADJ_FLAG + " == 'true'", self.consumer)
        self.assertIn(
            "needs.detect.outputs." + CONFORMANCE_FLAG + " == 'true'", self.consumer
        )
        for setup_name in ("Set up Go", "Set up Node", "Install uv"):
            with self.subTest(setup=setup_name):
                self.assertNotIn("if:", step(self.consumer, setup_name))
        self.assertIn(
            "if: needs.detect.outputs.run_contracts_adj_stdlib == 'true' || needs.detect.outputs.run_contracts_capability_cage == 'true'",
            step(self.consumer, "Set up Rust for ADJ stdlib contracts"),
        )
        self.assertNotIn("pub-cache:", self.consumer)

    def test_original_metadata_job_keeps_its_full_tree_and_other_checks(self) -> None:
        checkout = step(self.contracts, "Checkout")
        self.assertIn("fetch-depth: 0", checkout)
        self.assertIn("filter: blob:none", checkout)
        self.assertNotIn("sparse-checkout:", checkout)
        for setup in (
            "Set up Go",
            "Set up JDK 21 for native build-tool contract consumers",
            "Set up Gradle for native build-tool contract consumers",
            "Set up Dart for native build-tool contract consumers",
            "Set up Rust for ADJ and capability-cage contracts",
            "Install uv for the Python pin check",
        ):
            self.assertIn(f"- name: {setup}", self.contracts)
        self.assertIn("Verify repo-wide metadata contracts", self.contracts)
        self.assertIn("Verify capability cage contracts", self.contracts)
        self.assertIn("test_ci_metadata_consumer_split.py", self.contracts)
        self.assertNotIn("Verify ADJ stdlib contracts", self.contracts)
        self.assertNotIn("Verify build-tool conformance corpus", self.contracts)
        # This already required checker independently protects Torch and the
        # portfolio registration-assurance oracle. Neither can activate itself.
        metadata = step(self.contracts, "Verify repo-wide metadata contracts")
        marker = "      - name: Verify repo-wide metadata contracts\n"
        header, commands = metadata.split("        run: |\n", 1)
        self.assertEqual(header, marker, "metadata must have no condition or error suppression")
        for pattern in ("test_torch_embedding_warrant_ci_gate.py", "test_portfolio_checks.py"):
            invocation = (
                "          python3 -m unittest discover -s code/scripts/tests -p '"
                + pattern + "'"
            )
            self.assertEqual(commands.splitlines().count(invocation), 1,
                             f"required {pattern} needs one plain unsuppressed invocation")
        self.assertNotRegex(commands, r"(?m)^\s*(?:if|case|while|until)\b")
        job_header = self.contracts.split("\n    steps:\n", 1)[0]
        self.assertNotRegex(job_header, r"(?m)^    (?:if|continue-on-error):")

    def test_torch_guard_oracle_rejects_missing_or_suppressed_registration(self) -> None:
        # This checker already runs independently in required metadata. Mutate
        # its actual input to ensure Torch cannot silently unregister its guard.
        original = self.contracts
        invocation = "          python3 -m unittest discover -s code/scripts/tests -p 'test_torch_embedding_warrant_ci_gate.py'\n"
        marker = "      - name: Verify repo-wide metadata contracts\n"
        for label, altered in (
            ("missing", original.replace(invocation, "")),
            ("masked", original.replace(invocation, invocation.rstrip() + " || true\n")),
            ("conditional metadata", original.replace(marker, marker + "        if: false\n")),
            ("ignored metadata failure", original.replace(marker, marker + "        continue-on-error: true\n")),
            ("wrapped invocation", original.replace(invocation, "          if true; then\n" + invocation + "          fi\n")),
        ):
            with self.subTest(case=label):
                self.contracts = altered
                try:
                    with self.assertRaises(AssertionError):
                        self.test_original_metadata_job_keeps_its_full_tree_and_other_checks()
                finally:
                    self.contracts = original

    def test_portfolio_assurance_activation_oracle_rejects_altered_invocations(self) -> None:
        # Exercise the independent observer, not the omitted suite's self-check.
        original = self.contracts
        invocation = "          python3 -m unittest discover -s code/scripts/tests -p 'test_portfolio_checks.py'\n"
        self.assertEqual(original.count(invocation), 1)
        for label, altered in (
            ("missing", original.replace(invocation, "")),
            ("masked", original.replace(invocation, invocation.rstrip() + " || true\n")),
            ("valid redirect", original.replace(invocation,
                invocation.replace("test_portfolio_checks.py", "test_nn58_warrant_ci_gate.py"))),
        ):
            with self.subTest(case=label):
                self.contracts = altered
                try:
                    with self.assertRaises(AssertionError):
                        self.test_original_metadata_job_keeps_its_full_tree_and_other_checks()
                finally:
                    self.contracts = original

    def test_moved_step_commands_and_cgroup_lifecycle_remain_intact(self) -> None:
        adj = step(self.consumer, "Verify ADJ stdlib contracts")
        conformance = step(self.consumer, "Verify build-tool conformance corpus")
        self.assertIn("id: adj-stdlib", adj)
        self.assertIn("id: build-tool-conformance", conformance)
        self.assertIn(f"if: needs.detect.outputs.{ADJ_FLAG} == 'true'", adj)
        self.assertIn(
            f"if: needs.detect.outputs.{CONFORMANCE_FLAG} == 'true'", conformance
        )
        for command in (
            "cargo build --manifest-path code/packages/rust/adj-lang-cli/Cargo.toml --bin adj-formula-inventory",
            "cargo build --manifest-path code/packages/rust/adj-lang-cli/Cargo.toml --bin adj-formula-audit",
            "python3 -m unittest discover -s code/scripts/tests -p 'test_adj_stdlib_report.py'",
            "python3 -m unittest discover -s code/scripts/tests -p 'test_adj_stdlib_manifest.py'",
            "python3 -m unittest discover -s code/scripts/tests -p 'test_adj_stdlib_contiguity_screen.py'",
            "python3 -m unittest discover -s code/scripts/tests -p 'test_adj_stdlib_provenance.py'",
            "python3 code/scripts/adj_stdlib_report.py --format json --fail-on-unreferenced-tests",
            "python3 code/scripts/adj_stdlib_manifest.py --validate-json-schema",
            "python3 code/scripts/adj_stdlib_provenance.py verify",
        ):
            with self.subTest(command=command):
                self.assertIn(command, adj)
        for required in (
            'trap cleanup_adj_cgroup EXIT',
            'cleanup_adj_cgroup\n          trap - EXIT',
            'unset ADJ_PROVENANCE_CGROUP_ROOT',
            '/tmp/adj-stdlib-report.json',
            '/tmp/adj-stdlib-manifest.json',
            '/tmp/adj-stdlib-provenance.json',
        ):
            with self.subTest(required=required):
                self.assertIn(required, adj)
        for command in (
            "test_build_tool_conformance_schema.py",
            "test_build_tool_conformance_runner.py",
            "test_build_tool_boundary_sync.py",
            "test_build_tool_conformance_execution_schema.py",
            "test_build_tool_conformance_execution_runner.py",
            "test_build_tool_conformance_authority.py",
            "test_build_tool_conformance_backend_loader.py",
            "test_build_tool_conformance_capability_broker.py",
            "test_build_tool_conformance_linux_oci.py",
            "build_tool_conformance.py validate-corpus",
            "build_tool_conformance_execution.py validate-contract",
            "gradle --no-daemon --no-build-cache --max-workers=1 -p code/programs/java/build-tool clean check",
            "-Dkotlin.compiler.execution.strategy=in-process -Dkotlin.incremental=false -p code/programs/kotlin/build-tool clean check",
            "dart pub get && dart analyze --fatal-infos && dart test",
        ):
            with self.subTest(command=command):
                self.assertIn(command, conformance)

    @unittest.skipUnless(shutil.which("bash"), "consumer outcome check uses Bash")
    def test_consumer_outcome_check_fails_closed(self) -> None:
        verifier = step(self.consumer, "Verify selected consumer steps ran")
        self.assertIn("if: always()", verifier)
        script = shell_block(verifier)
        cases = (
            ("false", "skipped", "false", "skipped", True),
            ("true", "success", "false", "skipped", True),
            ("false", "skipped", "true", "success", True),
            ("true", "success", "true", "success", True),
            ("true", "skipped", "false", "skipped", False),
            ("true", "failure", "false", "skipped", False),
            ("false", "success", "false", "skipped", False),
            ("false", "skipped", "true", "cancelled", False),
            ("", "skipped", "false", "skipped", False),
            ("true", "success", "malformed", "skipped", False),
            ("true", "", "false", "skipped", False),
        )
        for adj_required, adj_result, conformance_required, conformance_result, accepted in cases:
            with self.subTest(
                adj=(adj_required, adj_result),
                conformance=(conformance_required, conformance_result),
            ):
                env = os.environ.copy()
                env.update(
                    ADJ_REQUIRED=adj_required,
                    ADJ_RESULT=adj_result,
                    CONFORMANCE_REQUIRED=conformance_required,
                    CONFORMANCE_RESULT=conformance_result,
                    SOURCE_REGISTRY_REQUIRED="false",
                    SOURCE_REGISTRY_RESULT="skipped",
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

    @unittest.skipUnless(shutil.which("bash"), "consumer outcome check uses Bash")
    def test_source_registry_outcome_check_fails_closed(self) -> None:
        script = shell_block(step(self.consumer, "Verify selected consumer steps ran"))
        # (registry required, conformance required, registry result, accepted)
        cases = (
            ("false", "false", "skipped", True),
            ("true", "false", "success", True),
            # The full conformance step already runs the test, so the
            # registry-only step is deliberately skipped there.
            ("true", "true", "skipped", True),
            ("false", "true", "skipped", True),
            # Selected but skipped, failed, or cancelled must never pass.
            ("true", "false", "skipped", False),
            ("true", "false", "failure", False),
            ("true", "false", "cancelled", False),
            # Unselected but it ran, or the selector output is missing.
            ("false", "false", "success", False),
            ("", "false", "skipped", False),
            ("malformed", "false", "skipped", False),
            ("true", "false", "", False),
        )
        for registry_required, conformance_required, registry_result, accepted in cases:
            with self.subTest(
                registry=(registry_required, registry_result),
                conformance=conformance_required,
            ):
                env = os.environ.copy()
                env.update(
                    ADJ_REQUIRED="false",
                    ADJ_RESULT="skipped",
                    CONFORMANCE_REQUIRED=conformance_required,
                    CONFORMANCE_RESULT="success" if conformance_required == "true" else "skipped",
                    SOURCE_REGISTRY_REQUIRED=registry_required,
                    SOURCE_REGISTRY_RESULT=registry_result,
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
                    completed.returncode == 0, accepted, completed.stdout + completed.stderr
                )

    def test_source_registry_step_runs_exactly_one_test_and_never_fails_open(self) -> None:
        registry = step(self.consumer, "Verify language source-input registry coverage")
        self.assertIn("id: build-tool-source-registry", registry)
        self.assertIn(f"needs.detect.outputs.{REGISTRY_FLAG} == 'true'", registry)
        self.assertIn(f"needs.detect.outputs.{CONFORMANCE_FLAG} != 'true'", registry)
        self.assertIn(
            "-k test_language_source_input_registry_covers_reviewed_repository_inputs",
            registry,
        )
        # `-k` that matches nothing exits 0; the step must reject that.
        self.assertIn("grep -qx 'Ran 1 test in .*'", registry)
        self.assertIn("grep -qx 'OK'", registry)
        self.assertIn('$RUNNER_TEMP', registry)
        self.assertIn('test "${PIPESTATUS[0]}" -eq 0', registry)
        self.assertIn(
            f"{REGISTRY_FLAG}: ${{{{ steps.detect.outputs.{REGISTRY_FLAG} }}}}", self.ci
        )

    def test_required_rollup_depends_on_consumer_and_checks_all_selectors(self) -> None:
        needs = self.rollup.split("if: always()", 1)[0]
        self.assertIn("consumer-validation", needs)
        for exact in (
            "ADJ_CONSUMER_REQUIRED: ${{ needs.detect.outputs.run_contracts_adj_stdlib }}",
            "BUILD_TOOL_CONFORMANCE_REQUIRED: ${{ needs.detect.outputs.run_contracts_build_tool_conformance }}",
            "CONSUMER_VALIDATION_RESULT: ${{ needs['consumer-validation'].result }}",
        ):
            with self.subTest(binding=exact):
                self.assertIn(exact, self.rollup)
        self.assertIn(
            "BUILD_TOOL_SOURCE_REGISTRY_REQUIRED: ${{ needs.detect.outputs."
            + REGISTRY_FLAG
            + " }}",
            self.rollup,
        )
        self.assertIn("false:false:false:skipped", self.rollup)
        self.assertIn("false:false:true:success", self.rollup)
        self.assertIn("true:true:*:success", self.rollup)
        # A missing selector output must fail the rollup, not read as false.
        self.assertIn("source-input registry selector is missing or malformed", self.rollup)


if __name__ == "__main__":
    unittest.main()
