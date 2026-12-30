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
JAVA_FLAG = "run_contracts_build_tool_java_conformance"
KOTLIN_FLAG = "run_contracts_build_tool_kotlin_conformance"
DART_FLAG = "run_contracts_build_tool_dart_conformance"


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


def require_model_step_profile(model: str) -> None:
    """Admit this job's small text dialect; this is not a YAML interpreter.

    Enumerate every step so quoted keys or aliases cannot silently introduce
    another action. Model payloads and reciprocal routes are checked first by
    their owning assertions; this shared profile adds a bounded syntax fence.
    """
    assert model.count("    steps:\n") == 1, "step profile needs one plain steps list"
    blocks: list[tuple[str, list[str]]] = []
    for line in model.split("    steps:\n", 1)[1].splitlines():
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        if line.startswith("      - "):
            match = re.fullmatch(r"      - name: ([A-Za-z0-9][A-Za-z0-9 ._()/+-]*)", line)
            assert match, "step profile rejects encoded or unnamed steps"
            blocks.append((match[1], []))
        else:
            assert blocks, "step profile content before named step"
            blocks[-1][1].append(line)
    actions = {
        "Check out source": (
            "        uses: actions/checkout@v7", "        with:",
            "          persist-credentials: false",
        ),
        "Set up Node 22.23.5": (
            "        uses: actions/setup-node@v7", "        with:",
            "          node-version: '22.23.5'", "          cache: npm",
            "          cache-dependency-path: code/packages/typescript/warrant-compiler/package-lock.json",
        ),
        "Set up Python for model CI binding": (
            "        uses: actions/setup-python@5fda3b95a4ea91299a34e894583c3862153e4b97 # v7.0.0",
            "        with:", "          python-version: '3.13.17'",
        ),
    }
    seen: list[str] = []
    names: set[str] = set()
    for name, lines in blocks:
        assert name not in names, "step profile rejects duplicate step names"
        names.add(name)
        if name in actions:
            assert tuple(lines) == actions[name], "step profile changed known action"
            seen.append(name)
            continue
        fields: dict[str, str] = {}
        index = 0
        while index < len(lines):
            line = lines[index]
            if line == "        env:":
                assert "env" not in fields, "step profile rejects duplicate env"
                index += 1
                assert index < len(lines), "step profile needs exact compiler env"
                compiler_path = "${{ github.workspace }}/code/packages/typescript/warrant-compiler/dist/index.js"
                allowed_env = {
                    "          WARRANT_COMPILER_ENTRY: " + compiler_path: "WARRANT_COMPILER_ENTRY",
                    "          NN60_WARRANT_COMPILER: " + compiler_path: "NN60_WARRANT_COMPILER",
                }
                assert lines[index] in allowed_env, "step profile rejects unknown compiler env"
                fields["env"] = allowed_env[lines[index]]
            else:
                match = re.fullmatch(r"        (working-directory|run): (.+)", line)
                assert match, "step profile rejects unknown or encoded action fields"
                assert match[1] not in fields, "step profile rejects duplicate fields"
                fields[match[1]] = match[2]
            index += 1
        assert "run" in fields, "step profile needs a plain scalar run"
        command = fields["run"]
        assert (command.startswith("node ")
                or command in {"npm ci --ignore-scripts", "npm run build", "npm test"}
                or re.fullmatch(r"python3 -S code/scripts/tests/test_[a-z0-9_]+_warrant_ci_gate\.py", command)), "step profile rejects unknown non-model run"
        if "env" in fields:
            assert command.startswith("node "), "step profile compiler env is model-only"
            if fields["env"] == "NN60_WARRANT_COMPILER":
                assert name == "Test normalization model helper admission", "step profile NN60 helper name differs"
                assert command == (
                    "node --test --experimental-test-coverage "
                    "--test-coverage-include='**/normalization_model_contract.mjs' "
                    "code/packages/python/ml-framework-torch/tools/test_normalization_contract.mjs"
                ), "step profile NN60 helper command differs"
                assert set(fields) == {"env", "run"}, "step profile NN60 helper fields differ"
        if "working-directory" in fields:
            assert re.fullmatch(r"[A-Za-z0-9_./-]+", fields["working-directory"]), "step profile rejects encoded cwd"
    assert seen == list(actions), "step profile requires ordered unique known actions"


ENCODED_MODEL_OVERRIDE_STEPS = (
    '      - name: Override Python\n        "uses": actions/setup-python@v7\n        with:\n          python-version: "3.11"\n',
    '      - name: Override Python\n        uses: "actions/setup-python@v7"\n        with:\n          python-version: "3.11"\n',
    '      - name: Override Python\n        "\\u0075ses": actions/setup-python@v7\n        with:\n          python-version: "3.11"\n',
    '      - {name: Override Python, uses: "actions/setup-python@v7", with: {python-version: "3.11"}}\n',
    '      - name: Override Python\n        <<: {uses: "actions/setup-python@v7", with: {python-version: "3.11"}}\n',
    '      - &override\n        name: Override Python\n        uses: "actions/setup-python@v7"\n        with: {python-version: "3.11"}\n      - *override\n',
    '      - name: Unknown action\n        uses: arbitrary/action@v1\n',
)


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
            f"if: needs.detect.outputs.{ADJ_FLAG} == 'true' || needs.detect.outputs.{CONFORMANCE_FLAG} == 'true' || needs.detect.outputs.{JAVA_FLAG} == 'true' || needs.detect.outputs.{KOTLIN_FLAG} == 'true' || needs.detect.outputs.{DART_FLAG} == 'true' || needs.detect.outputs.{REGISTRY_FLAG} == 'true'",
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
            "cache-read-only: true",
        ):
            with self.subTest(setting=exact):
                self.assertIn(exact, self.consumer)
        self.assertIn("distribution: 'temurin'", self.consumer)
        self.assertNotIn("setup-python@", self.consumer)
        # uv comes from our own action, which has no cache to write: it is one
        # composite action with no `uses:` step at all.
        self.assertIn("uses: ./.github/actions/setup-uv\n", step(self.consumer, "Install uv"))
        action = Path(__file__).resolve().parents[3] / ".github/actions/setup-uv/action.yml"
        self.assertNotIn("uses:", action.read_text(encoding="utf-8"))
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
            "Set up Rust for ADJ and capability-cage contracts",
            "Install uv for the Python pin check",
        ):
            self.assertIn(f"- name: {setup}", self.contracts)
        for setup in (
            "Set up JDK 21 for build-tool conformance",
            "Set up Gradle for build-tool conformance",
            "Set up Dart for build-tool conformance",
        ):
            self.assertIn(f"- name: {setup}", self.consumer)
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
        self.assertEqual(
            header,
            marker
            + "        id: metadata-contracts\n"
            + "        if: needs.detect.outputs.contracts_required == 'true'\n"
            + "        env:\n"
            + "          BENCHMARK_CONTENT_DIFF_BASE: ${{ needs.detect.outputs.metadata_diff_base }}\n",
            "metadata step must use the exact package-local selector and benchmark base",
        )
        for pattern in ("test_torch_embedding_warrant_ci_gate.py", "test_portfolio_checks.py"):
            invocation = (
                "          python3 -m unittest discover -s code/scripts/tests -p '"
                + pattern + "'"
            )
            self.assertEqual(commands.splitlines().count(invocation), 1,
                             f"required {pattern} needs one plain unsuppressed invocation")
        self.assertNotRegex(commands, r"(?m)^\s*(?:if|case|while|until)\b")
        job_header = self.contracts.split("\n    steps:\n", 1)[0]
        self.assertNotRegex(job_header, r"(?m)^    (?:if|env):")
        self.assertNotRegex(job_header, r"(?m)^    continue-on-error:")

    def test_unconditional_contracts_job_preserves_the_old_step_selector(self) -> None:
        # Mosaic forbids a whole-job selector, so each pre-existing metadata
        # bundle keeps the same selection at step scope. Its own Mosaic and
        # VOS selectors remain independent.
        contracts = job(self.ci, "contracts")
        metadata_only = (
            "Reject double-encoded UTF-8 in the human-languages corpus",
            "Verify the repository-source-input boundary is in sync",
            "Set up Node for the document-shard registry",
            "Verify sharded documents rebuild",
            "Verify Cargo lockfiles are current",
            "Install uv for the Python pin check",
            "Verify repo-wide metadata contracts",
            "Set up Python for language frontend oracle replay",
            "Verify language frontend neutral fixtures",
        )
        for name in metadata_only:
            with self.subTest(step=name):
                selected_step = step(contracts, name)
                self.assertIn(
                    "        if: needs.detect.outputs.contracts_required == 'true'\n",
                    selected_step,
                )
        capability = (
            "needs.detect.outputs.contracts_required == 'true' || "
            "needs.detect.outputs.run_contracts_capability_cage == 'true'"
        )
        for name in ("Set up Go", "Install Python contract dependencies"):
            with self.subTest(step=name):
                self.assertIn(f"        if: {capability}\n", step(contracts, name))
        self.assertIn(
            "        if: needs.detect.outputs.mosaic_capability_mode != 'none'\n",
            step(contracts, "Mosaic capability gate"),
        )
        self.assertIn(
            "        if: github.event_name == 'pull_request'\n",
            step(contracts, "Guard VOS capacity results (commits after the recording touch only code/specs)"),
        )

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

    def assert_tf_guard_routes(self, source: str) -> None:
        """Independent literal binding: TF cannot certify its own registration."""
        contracts = job(source, "contracts")
        metadata_name = "Verify repo-wide metadata contracts"
        self.assertEqual(contracts.count(f"      - name: {metadata_name}\n"), 1)
        metadata = step(contracts, metadata_name)
        header, commands = metadata.split("        run: |\n", 1)
        self.assertEqual(
            header,
            f"      - name: {metadata_name}\n"
            "        id: metadata-contracts\n"
            "        if: needs.detect.outputs.contracts_required == 'true'\n"
            "        env:\n"
            "          BENCHMARK_CONTENT_DIFF_BASE: ${{ needs.detect.outputs.metadata_diff_base }}\n",
        )
        for filename in ("test_tf_warrant_ci_gate.py", "test_ci_metadata_consumer_split.py"):
            invocation = f"          python3 -m unittest discover -s code/scripts/tests -p '{filename}'"
            self.assertEqual(commands.splitlines().count(invocation), 1)
        self.assertNotRegex(commands, r"(?m)^\s*(?:if|case|while|until)\b")
        model = job(source, "torch-embedding-warrant-model")
        self.assertEqual(model.count("uses: actions/setup-python@"), 1)
        bootstrap = "Set up Python for model CI binding"
        preflight = "Verify TensorFlow model CI binding"
        for name in (bootstrap, preflight):
            self.assertEqual(model.count(f"      - name: {name}\n"), 1)
        self.assertEqual(step(model, bootstrap).rstrip(),
                         "      - name: Set up Python for model CI binding\n"
                         "        uses: actions/setup-python@5fda3b95a4ea91299a34e894583c3862153e4b97 # v7.0.0\n"
                         "        with:\n          python-version: '3.13.17'")
        self.assertEqual(step(model, preflight).rstrip(),
                         "      - name: Verify TensorFlow model CI binding\n"
                         "        working-directory: .\n"
                         "        run: python3 -S code/scripts/tests/test_tf_warrant_ci_gate.py")
        self.assertLess(model.index(f"      - name: {bootstrap}\n"),
                        model.index(f"      - name: {preflight}\n"))
        self.assertLess(model.index(f"      - name: {preflight}\n"),
                        model.index("      - name: Install Warrant compiler dependencies\n"))
        require_model_step_profile(model)

    def test_tf_guard_has_independent_metadata_and_model_preflight_bindings(self) -> None:
        self.assert_tf_guard_routes(self.ci)

    def test_tf_binding_allows_other_independent_model_steps(self) -> None:
        marker = "      - name: Install Warrant compiler dependencies\n"
        extra = "      - name: Another independent model\n        run: node another_model.mjs\n"
        self.assert_tf_guard_routes(self.ci.replace(marker, extra + marker))
        keras = ("      - name: Profile test Keras preflight\n"
                 "        working-directory: .\n"
                 "        run: python3 -S code/scripts/tests/test_keras_warrant_ci_gate.py\n")
        bounded_env = ("      - name: Profile test bounded model\n"
                       "        env:\n"
                       "          WARRANT_COMPILER_ENTRY: ${{ github.workspace }}/code/packages/typescript/warrant-compiler/dist/index.js\n"
                       "        run: node another_model.mjs\n")
        self.assert_tf_guard_routes(self.ci.replace(marker, keras + bounded_env + marker))

    def test_tf_binding_admits_canonical_normalization_helper(self) -> None:
        marker = "      - name: Verify TensorFlow model CI binding\n"
        helper = "      - name: Test normalization model helper admission\n        env:\n          NN60_WARRANT_COMPILER: ${{ github.workspace }}/code/packages/typescript/warrant-compiler/dist/index.js\n        run: node --test --experimental-test-coverage --test-coverage-include='**/normalization_model_contract.mjs' code/packages/python/ml-framework-torch/tools/test_normalization_contract.mjs\n"
        # The actual composed workflow may already contain this exact helper.
        candidate = self.ci if "      - name: Test normalization model helper admission\n" in self.ci else self.ci.replace(marker, helper + marker)
        self.assert_tf_guard_routes(candidate)

    def test_tf_profile_rejects_unbounded_model_environments(self) -> None:
        marker = "      - name: Verify TensorFlow model CI binding\n"
        compiler = "${{ github.workspace }}/code/packages/typescript/warrant-compiler/dist/index.js"
        helper = "      - name: Test normalization model helper admission\n        env:\n          NN60_WARRANT_COMPILER: ${{ github.workspace }}/code/packages/typescript/warrant-compiler/dist/index.js\n        run: node --test --experimental-test-coverage --test-coverage-include='**/normalization_model_contract.mjs' code/packages/python/ml-framework-torch/tools/test_normalization_contract.mjs\n"
        model = job(self.ci, "torch-embedding-warrant-model")
        helper_name = "Test normalization model helper admission"
        if f"      - name: {helper_name}\n" in model:
            model = model.replace(step(model, helper_name), "")
        preflight = ("      - name: Profile environment preflight\n"
                     "        env:\n          WARRANT_COMPILER_ENTRY: " + compiler + "\n"
                     "        run: python3 -S code/scripts/tests/test_keras_warrant_ci_gate.py\n")
        for label, extra, reason in (
            ("preflight existing key", preflight, "model-only"),
            ("preflight NN60 key", preflight.replace("WARRANT_COMPILER_ENTRY", "NN60_WARRANT_COMPILER"), "model-only"),
            ("wrong path", helper.replace(compiler, "/tmp/compiler.js"), "unknown compiler env"),
            ("unknown key", helper.replace("NN60_WARRANT_COMPILER", "PATH"), "unknown compiler env"),
            ("extra entry", helper.replace("        run:", "          PATH: /tmp/bin\n        run:"), "unknown or encoded action fields"),
            ("quoted key", helper.replace("NN60_WARRANT_COMPILER:", '"NN60_WARRANT_COMPILER":'), "unknown compiler env"),
            ("quoted value", helper.replace(compiler, '"' + compiler + '"'), "unknown compiler env"),
            ("flow env", helper.replace("        env:\n          NN60_WARRANT_COMPILER: " + compiler, "        env: {NN60_WARRANT_COMPILER: compiler}"), "unknown or encoded action fields"),
            ("wrong name", helper.replace(helper_name, "Other helper"), "NN60 helper name differs"),
            ("wrong command", helper.replace("node --test --experimental-test-coverage", "node --test"), "NN60 helper command differs"),
            ("npm env", helper.split("        run:", 1)[0] + "        run: npm test\n", "model-only"),
        ):
            with self.subTest(case=label), self.assertRaisesRegex(AssertionError, reason):
                require_model_step_profile(model.replace(marker, extra + marker))

    def test_tf_binding_rejects_encoded_action_overrides(self) -> None:
        marker = "      - name: Verify TensorFlow model CI binding\n"
        for extra in ENCODED_MODEL_OVERRIDE_STEPS:
            with self.subTest(override=extra), self.assertRaises(AssertionError):
                self.assert_tf_guard_routes(self.ci.replace(marker, extra + marker))

    def test_tf_bootstrap_rejects_another_python_setup(self) -> None:
        marker = "      - name: Install Warrant compiler dependencies\n"
        extra = "      - name: Another Python setup\n        uses: actions/setup-python@v7\n        with:\n          python-version: '3.11'\n"
        with self.assertRaises(AssertionError):
            self.assert_tf_guard_routes(self.ci.replace(marker, extra + marker))

    def test_tf_routing_oracle_rejects_bounded_suppression_profiles(self) -> None:
        invocation = "          python3 -m unittest discover -s code/scripts/tests -p 'test_tf_warrant_ci_gate.py'\n"
        bootstrap = "      - name: Set up Python for model CI binding\n"
        preflight = "      - name: Verify TensorFlow model CI binding\n"
        metadata = "      - name: Verify repo-wide metadata contracts\n"
        for label, altered in (
            ("missing", self.ci.replace(invocation, "")),
            ("redirected", self.ci.replace("-p 'test_tf_warrant_ci_gate.py'", "-p 'test_neural_framework_ci_gate.py'")),
            ("masked", self.ci.replace(invocation, invocation.rstrip() + " || true\n")),
            ("conditional metadata", self.ci.replace(metadata, metadata + "        if: false\n")),
            ("ignored metadata failure", self.ci.replace(metadata, metadata + "        continue-on-error: true\n")),
            ("conditional bootstrap", self.ci.replace(bootstrap, bootstrap + "        if: false\n")),
            ("ignored bootstrap failure", self.ci.replace(bootstrap, bootstrap + "        continue-on-error: true\n")),
            ("conditional preflight", self.ci.replace(preflight, preflight + "        if: false\n")),
            ("ignored preflight failure", self.ci.replace(preflight, preflight + "        continue-on-error: true\n")),
            ("masked preflight", self.ci.replace("run: python3 -S code/scripts/tests/test_tf_warrant_ci_gate.py", "run: python3 -S code/scripts/tests/test_tf_warrant_ci_gate.py || true")),
            ("wrong version", self.ci.replace("python-version: '3.13.17'", "python-version: '3.11.0'")),
            ("duplicate bootstrap", self.ci.replace(bootstrap, bootstrap + bootstrap)),
            ("missing preflight", self.ci.replace(step(job(self.ci, "torch-embedding-warrant-model"), "Verify TensorFlow model CI binding"), "")),
            ("wrong bootstrap action", self.ci.replace("setup-python@5fda3b95a4ea91299a34e894583c3862153e4b97", "setup-python@v7")),
            ("wrong bootstrap order", self.ci.replace(step(job(self.ci, "torch-embedding-warrant-model"), "Set up Python for model CI binding"), "").replace("      - name: Install Warrant compiler dependencies\n", step(job(self.ci, "torch-embedding-warrant-model"), "Set up Python for model CI binding") + "      - name: Install Warrant compiler dependencies\n")),
        ):
            with self.subTest(case=label), self.assertRaises(AssertionError):
                self.assert_tf_guard_routes(altered)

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
        ):
            with self.subTest(command=command):
                self.assertIn(command, conformance)
        java = step(self.consumer, "Verify Java build-tool port")
        kotlin = step(self.consumer, "Verify Kotlin build-tool port")
        dart = step(self.consumer, "Verify Dart build-tool port")
        for port, port_step, flag, command in (
            ("Java", java, JAVA_FLAG,
             "gradle --no-daemon --no-build-cache --max-workers=1 -p code/programs/java/build-tool clean check"),
            ("Kotlin", kotlin, KOTLIN_FLAG,
             "gradle --no-daemon --no-build-cache --max-workers=1 -Dkotlin.compiler.execution.strategy=in-process -Dkotlin.incremental=false -p code/programs/kotlin/build-tool clean check"),
            ("Dart", dart, DART_FLAG,
             "(cd code/programs/dart/build-tool && dart pub get && dart analyze --fatal-infos && dart test)"),
        ):
            with self.subTest(port=port):
                self.assertIn(f"needs.detect.outputs.{flag} == 'true'", port_step)
                self.assertIn(command, port_step)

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
                    JAVA_REQUIRED="false",
                    JAVA_RESULT="skipped",
                    KOTLIN_REQUIRED="false",
                    KOTLIN_RESULT="skipped",
                    DART_REQUIRED="false",
                    DART_RESULT="skipped",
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
    def test_optional_build_tool_port_outcomes_fail_closed(self) -> None:
        script = shell_block(step(self.consumer, "Verify selected consumer steps ran"))
        cases = (
            ("false", "skipped", True),
            ("true", "success", True),
            ("true", "failure", False),
            ("true", "skipped", False),
            ("false", "success", False),
            ("false", "cancelled", False),
            ("", "skipped", False),
            ("malformed", "skipped", False),
        )
        for lane in ("JAVA", "KOTLIN", "DART"):
            for required, result, accepted in cases:
                with self.subTest(lane=lane, required=required, result=result):
                    env = os.environ.copy()
                    env.update(
                        ADJ_REQUIRED="false",
                        ADJ_RESULT="skipped",
                        CONFORMANCE_REQUIRED="false",
                        CONFORMANCE_RESULT="skipped",
                        SOURCE_REGISTRY_REQUIRED="false",
                        SOURCE_REGISTRY_RESULT="skipped",
                        JAVA_REQUIRED="false",
                        JAVA_RESULT="skipped",
                        KOTLIN_REQUIRED="false",
                        KOTLIN_RESULT="skipped",
                        DART_REQUIRED="false",
                        DART_RESULT="skipped",
                    )
                    env[f"{lane}_REQUIRED"] = required
                    env[f"{lane}_RESULT"] = result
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
                    JAVA_REQUIRED="false",
                    JAVA_RESULT="skipped",
                    KOTLIN_REQUIRED="false",
                    KOTLIN_RESULT="skipped",
                    DART_REQUIRED="false",
                    DART_RESULT="skipped",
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
        for flag, variable in (
            (JAVA_FLAG, "BUILD_TOOL_JAVA_REQUIRED"),
            (KOTLIN_FLAG, "BUILD_TOOL_KOTLIN_REQUIRED"),
            (DART_FLAG, "BUILD_TOOL_DART_REQUIRED"),
        ):
            expected = variable + ": ${{ needs.detect.outputs." + flag + " }}"
            self.assertIn(expected, self.rollup)
        self.assertIn("for selector in", self.rollup)
        for selector in (
            "ADJ_CONSUMER_REQUIRED",
            "BUILD_TOOL_CONFORMANCE_REQUIRED",
            "BUILD_TOOL_JAVA_REQUIRED",
            "BUILD_TOOL_KOTLIN_REQUIRED",
            "BUILD_TOOL_DART_REQUIRED",
            "BUILD_TOOL_SOURCE_REGISTRY_REQUIRED",
        ):
            self.assertIn(f'"${selector}"', self.rollup)
        self.assertIn("metadata consumer selector is missing or malformed", self.rollup)
        self.assertIn(
            'case "$ADJ_CONSUMER_REQUIRED:$BUILD_TOOL_CONFORMANCE_REQUIRED:$BUILD_TOOL_JAVA_REQUIRED:$BUILD_TOOL_KOTLIN_REQUIRED:$BUILD_TOOL_DART_REQUIRED:$BUILD_TOOL_SOURCE_REGISTRY_REQUIRED" in',
            self.rollup,
        )
        self.assertIn("*true*)", self.rollup)
        self.assertIn('if [ "$CONSUMER_VALIDATION_RESULT" != success ]; then', self.rollup)
        self.assertIn('if [ "$CONSUMER_VALIDATION_RESULT" != skipped ]; then', self.rollup)
        # A missing selector output must fail the rollup, not read as false.


if __name__ == "__main__":
    unittest.main()
