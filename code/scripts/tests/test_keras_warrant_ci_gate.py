"""NN64 contracts for the real shared job and required metadata catalogue."""

from __future__ import annotations

import json
import os
import random
import re
import shutil
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path

from test_torch_embedding_warrant_ci_gate import job

ROOT = Path(__file__).resolve().parents[3]
GATE = "torch-embedding-warrant-model"
PACKAGE = "code/packages/python/ml-framework-keras"
CATALOGUE = "code/scripts/portfolio_checks.d/keras-warrant-ci.json"
COMPILER = "${{ github.workspace }}/code/packages/typescript/warrant-compiler/dist/index.js"
COMMAND = ["-m", "unittest", "discover", "-s", "code/scripts/tests", "-p", "test_keras_warrant_ci_gate.py"]
PREFLIGHT = "Verify Keras model CI binding"
PREFLIGHT_RUN = "python3 -S code/scripts/tests/test_keras_warrant_ci_gate.py"
STEPS = {
    "Validate Keras embedding Warrant model": "node tools/validate_embedding_model.mjs",
    "Test Keras Warrant model admission": (
        "node --experimental-test-coverage "
        "--test-coverage-include='**/tools/embedding_model_contract.mjs' "
        "tests/test_embedding_warrant.mjs"
    ),
}
INPUTS = (
    f"{PACKAGE}/ml_framework_keras.warrant",
    f"{PACKAGE}/tools/validate_embedding_model.mjs",
    f"{PACKAGE}/tools/embedding_model_contract.mjs",
    f"{PACKAGE}/tests/test_embedding_warrant.mjs",
    "code/specs/NN56-keras-embedding-autograd.md",
    "code/specs/NN64-keras-warrant-model-ci.md",
    "code/scripts/tests/test_keras_warrant_ci_gate.py",
    "code/programs/go/build-tool/internal/cigates/keras_warrant_ci_test.go",
    CATALOGUE,
    "code/scripts/portfolio_checks.py",
)
DISPATCH = "python3 code/scripts/portfolio_checks.py"
PREFIX = [
    "python3 code/scripts/validate_dsp_filter_assurance_inventory.py --repo-root . --self-test",
    "python3 code/scripts/lessons.py validate",
    "python3 -m unittest discover -s code/scripts/tests -p 'test_lessons.py'",
    DISPATCH,
]


def model_step(ci: str, name: str) -> str:
    source = job(ci, GATE)
    marker = f"      - name: {name}\n"
    assert marker in source, "required Keras model step missing"
    return source.split(marker, 1)[1].split("\n      - name:", 1)[0]


def require_step_profile(ci: str) -> None:
    caller = job(ci, GATE)
    marker = "    steps:\n"
    assert caller.count(marker) == 1, "bootstrap step profile needs one plain steps list"
    blocks: list[tuple[str, list[str]]] = []
    for line in caller.split(marker, 1)[1].splitlines():
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        if line.startswith("      - "):
            match = re.fullmatch(r"      - name: ([A-Za-z0-9][A-Za-z0-9 ._()/+-]*)", line)
            assert match, "bootstrap step profile rejects encoded/unnamed steps"
            blocks.append((match[1], []))
        else:
            assert blocks, "bootstrap step profile has content before first named step"
            blocks[-1][1].append(line)
    actions = {
        "Check out source": (
            "        uses: actions/checkout@v7",
            "        with:",
            "          persist-credentials: false",
        ),
        "Set up Node 22.23.5": (
            "        uses: actions/setup-node@v7",
            "        with:",
            "          node-version: '22.23.5'",
            "          cache: npm",
            "          cache-dependency-path: code/packages/typescript/warrant-compiler/package-lock.json",
        ),
        "Set up Python for model CI binding": (
            "        uses: actions/setup-python@5fda3b95a4ea91299a34e894583c3862153e4b97 # v7.0.0",
            "        with:",
            "          python-version: '3.13.17'",
        ),
    }
    allowed_commands = {
        "npm ci --ignore-scripts", "npm run build", "npm test", PREFLIGHT_RUN,
    }
    # NN58 owns these two exact compiler bindings. This is a finite shape
    # admission beside its independent payload guard, never a generic env grant.
    nn58_commands = {
        "Test NN58 model admission": (
            "node --experimental-test-coverage --test-coverage-include='**/nn58_warrant_contract.mjs' "
            "--test code/packages/python/neural-graph-vm/tests/test_nn58_warrant.mjs"
        ),
        "Validate NN58 scalar VM Warrant model":
            "node code/packages/python/neural-graph-vm/tests/run_nn58_warrant.mjs",
    }
    seen: list[str] = []
    for name, lines in blocks:
        if name in actions:
            assert tuple(lines) == actions[name], "bootstrap step profile changed known action"
            seen.append(name)
            continue
        # A single reviewed helper uses an explicit current-job compiler env.
        # Admit its full plain shape, never a general env or PATH facility.
        if name == "Test normalization model helper admission":
            assert tuple(lines) == (
                "        env:",
                f"          NN60_WARRANT_COMPILER: {COMPILER}",
                (
                    "        run: node --test --experimental-test-coverage "
                    "--test-coverage-include='**/normalization_model_contract.mjs' "
                    "code/packages/python/ml-framework-torch/tools/test_normalization_contract.mjs"
                ),
            ), "helper environment step profile changed"
            continue
        if name in nn58_commands:
            assert tuple(lines) == (
                "        env:",
                f"          WARRANT_COMPILER_ENTRY: {COMPILER}",
                "        run: " + nn58_commands[name],
            ), "NN58 environment step profile changed"
            continue
        fields: dict[str, str] = {}
        for line in lines:
            match = re.fullmatch(r"        (working-directory|run): (.+)", line)
            assert match, "bootstrap step profile rejects unknown/encoded action fields"
            assert match[1] not in fields, "bootstrap step profile rejects duplicate fields"
            fields[match[1]] = match[2]
        assert "run" in fields, "bootstrap step profile needs a plain scalar model run"
        binding = (
            name.startswith("Verify ") and name.endswith(" model CI binding")
            and re.fullmatch(r"python3 -S code/scripts/tests/test_[a-z0-9_]+_warrant_ci_gate\.py", fields["run"])
        )
        assert fields["run"].startswith("node ") or fields["run"] in allowed_commands or binding, "bootstrap step profile rejects unknown non-model run"
        if "working-directory" in fields:
            assert re.fullmatch(r"[A-Za-z0-9_./-]+", fields["working-directory"]), "bootstrap step profile rejects encoded working directory"
    assert seen == list(actions), "bootstrap step profile requires unique ordered known actions"


def require_python_bootstrap(ci: str) -> None:
    require_step_profile(ci)
    caller = job(ci, GATE)
    marker = "      - name: Set up Python for model CI binding\n"
    action = "uses: actions/setup-python@5fda3b95a4ea91299a34e894583c3862153e4b97 # v7.0.0"
    assert caller.count(marker) == 1, "bootstrap named step must be unique"
    payload = caller.split(marker, 1)[1].split("\n      - name:", 1)[0]
    expected = action + "\n        with:\n          python-version: '3.13.17'"
    assert payload.strip() == expected, "bootstrap known profile differs or is suppressed"
    actions = [line.strip() for line in caller.splitlines()
               if line.strip().startswith("uses: actions/setup-python@")]
    assert actions == [action], "bootstrap must be the single shared Python setup"
    preflight = f"      - name: {PREFLIGHT}\n"
    assert caller.count(preflight) == 1, "bootstrap needs one independent preflight"
    assert caller.index(marker) < caller.index(preflight), "bootstrap must precede preflight"


def require_payloads(ci: str) -> None:
    for name, command in STEPS.items():
        lines = [line.strip() for line in model_step(ci, name).splitlines()
                 if line.strip() and not line.lstrip().startswith("#")]
        assert lines == [f"working-directory: {PACKAGE}", f'run: {command} "{COMPILER}"'], "Keras payload/header differs or is masked"


    lines = [line.strip() for line in model_step(ci, PREFLIGHT).splitlines()
             if line.strip() and not line.lstrip().startswith("#")]
    assert lines == ["working-directory: .", "run: " + PREFLIGHT_RUN], "independent Keras preflight payload/header differs or is masked"
    require_python_bootstrap(ci)


def require_metadata_binding(ci: str, catalogue: object) -> None:
    contracts = job(ci, "contracts")
    header = contracts.split("    steps:\n", 1)[0]
    admitted = {"name", "needs", "runs-on", "timeout-minutes", "permissions", "outputs"}
    assert not any(line.startswith("    if:") for line in header), "metadata job suppression/header differs"
    assert not any(line.startswith("    env:") for line in header), "metadata job suppression/header differs"
    for line in header.splitlines():
        if line.startswith("    ") and not line.startswith("     ") and not line.lstrip().startswith("#"):
            assert line.strip().split(":", 1)[0] in admitted, "metadata job suppression/header differs"
    marker = "      - name: Verify repo-wide metadata contracts\n"
    assert marker in contracts, "required metadata step missing"
    metadata = contracts.split(marker, 1)[1].split("\n      - name:", 1)[0]
    assert "        run: |\n" in metadata, "required metadata run missing"
    before_run, shell = metadata.split("        run: |\n", 1)
    assert before_run == (
        "        id: metadata-contracts\n"
        + "        if: needs.detect.outputs.contracts_required == 'true'\n"
        + "        env:\n"
        + "          BENCHMARK_CONTENT_DIFF_BASE: ${{ needs.detect.outputs.metadata_diff_base }}\n"
    ), "metadata step suppression, selector, or benchmark scope differs"
    active = [line.strip() for line in shell.splitlines()
              if line.strip() and not line.lstrip().startswith("#")]
    assert active.count(DISPATCH) == 1, "required catalogue dispatcher missing/redirected/masked"
    assert active[:active.index(DISPATCH) + 1] == PREFIX, "metadata prefix can suppress dispatcher"
    assert isinstance(catalogue, dict) and set(catalogue) == {"description", "commands"}, "catalogue shape differs"
    assert isinstance(catalogue["description"], str) and catalogue["description"].strip(), "catalogue description missing"
    assert catalogue["commands"] == [COMMAND], "catalogue command missing/redirected/masked"


class KerasWarrantCIGateTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.ci = (ROOT / ".github/workflows/ci.yml").read_text()
        cls.registry = json.loads((ROOT / "code/specs/data/ci-gates.json").read_text())

    def test_stale_shared_python_bootstrap_is_rejected(self) -> None:
        # Owned text input, never foreign module state.
        current = "python-version: '3.13.17'"
        marker = "      - name: Set up Python for model CI binding\n"
        body = model_step(self.ci, "Set up Python for model CI binding")
        self.assertIn(current, body)
        self.assertEqual(self.ci.count(marker + body), 1)
        stale = self.ci.replace(
            marker + body,
            marker + body.replace(current, "python-version: '3.12.16'"),
            1,
        )
        self.assertNotEqual(stale, self.ci, "actual current bootstrap must be present")
        with self.assertRaisesRegex(AssertionError, "bootstrap"):
            require_python_bootstrap(stale)
        with self.assertRaisesRegex(AssertionError, "step profile"):
            require_step_profile(stale)

    def test_current_shared_python_bootstrap_is_admitted(self) -> None:
        require_python_bootstrap(self.ci)
        require_step_profile(self.ci)

    def test_actual_composed_nn58_profile_and_causal_ablation(self) -> None:
        names = ("Test NN58 model admission", "Validate NN58 scalar VM Warrant model")
        without = self.ci
        for name in names:
            block = "      - name: " + name + "\n" + model_step(self.ci, name)
            self.assertIn("          WARRANT_COMPILER_ENTRY: " + COMPILER, block)
            self.assertEqual(self.ci.count(block), 1)
            without = without.replace(block, "")
        # This ablation only diagnoses the admitted text profile. It is not an
        # activated workflow and does not qualify removal of another model.
        require_step_profile(without)
        require_step_profile(self.ci)

    def test_typed_nn58_environment_changes_are_rejected(self) -> None:
        require_step_profile(self.ci)  # A rejected positive cannot qualify mutants.
        for name in ("Test NN58 model admission", "Validate NN58 scalar VM Warrant model"):
            block = "      - name: " + name + "\n" + model_step(self.ci, name)
            variants = (
                block.replace("WARRANT_COMPILER_ENTRY:", "PATH:"),
                block.replace(COMPILER, "wrong/compiler.js"),
                block.replace("        env:\n", "        working-directory: elsewhere\n        env:\n"),
                block.replace("        env:\n", "        if: false\n        env:\n"),
                block.replace("        env:\n", "        continue-on-error: true\n        env:\n"),
                block.replace("        run: ", "        run: true # "),
                block.replace("          WARRANT_COMPILER_ENTRY:", "          EXTRA: unreviewed\n          WARRANT_COMPILER_ENTRY:"),
                block.replace("        env:\n", "        \"env\":\n"),
            )
            for bad in variants:
                self.assertNotEqual(block, bad)
                with self.subTest(step=name, payload=bad), self.assertRaisesRegex(AssertionError, "NN58 environment step profile"):
                    require_step_profile(self.ci.replace(block, bad))

    def test_nn58_compiler_value_bounded_corpus_and_no_general_env(self) -> None:
        require_step_profile(self.ci)
        rng = random.Random(64021306)
        for name in ("Test NN58 model admission", "Validate NN58 scalar VM Warrant model"):
            block = "      - name: " + name + "\n" + model_step(self.ci, name)
            for _ in range(32):
                value = "wrong/" + "".join(rng.choice("abcXYZ09_-/") for _ in range(rng.randrange(1, 33)))
                with self.subTest(step=name, compiler=value), self.assertRaisesRegex(AssertionError, "NN58 environment step profile"):
                    require_step_profile(self.ci.replace(block, block.replace(COMPILER, value)))
            renamed = block.replace(name, "Other independent model")
            with self.assertRaisesRegex(AssertionError, "step profile"):
                require_step_profile(self.ci.replace(block, renamed))

    def catalogue(self) -> dict:
        path = ROOT / CATALOGUE
        self.assertTrue(path.is_file() and not path.is_symlink(), "required Keras CI guard catalogue entry missing")
        return json.loads(path.read_text())

    def test_every_consumed_input_selects_existing_gate(self) -> None:
        paths = self.registry["gates"][GATE]["paths"]
        for path in INPUTS:
            with self.subTest(path=path):
                self.assertIn(path, paths)
        self.assertNotIn(f"{PACKAGE}/**", paths)

    def test_exact_job_payloads_share_one_compiler_and_preserve_torch(self) -> None:
        require_payloads(self.ci)
        source = job(self.ci, GATE)
        self.assertEqual(source.count("npm ci --ignore-scripts"), 1)
        self.assertEqual(source.count("run: npm run build"), 1)
        self.assertEqual(source.count("run: npm test"), 1)
        self.assertIn("node code/scripts/validate_torch_embedding_warrant.mjs", source)
        self.assertIn("uses: actions/setup-python@5fda3b95a4ea91299a34e894583c3862153e4b97", source)
        self.assertIn("python-version: '3.13.17'", source)
        self.assertNotIn("continue-on-error:", source)

    def test_required_metadata_and_catalogue_binding(self) -> None:
        require_metadata_binding(self.ci, self.catalogue())

    def test_actual_binding_rejects_suppression_and_redirected_registration(self) -> None:
        catalogue = self.catalogue()
        require_metadata_binding(self.ci, catalogue)  # Disabled baseline cannot be a mutant pass.
        variants = [
            (self.ci.replace(DISPATCH, DISPATCH + " --list"), catalogue, "dispatcher"),
            (self.ci.replace(DISPATCH, DISPATCH + " || true"), catalogue, "dispatcher"),
            (self.ci.replace(DISPATCH, "true"), catalogue, "dispatcher"),
            (self.ci.replace("      - name: Verify repo-wide metadata contracts\n", "      - name: Verify repo-wide metadata contracts\n        if: false\n"), catalogue, "step suppression"),
            (self.ci.replace("      - name: Verify repo-wide metadata contracts\n", "      - name: Verify repo-wide metadata contracts\n        continue-on-error: true\n"), catalogue, "step suppression"),
            (self.ci.replace("\n  contracts:\n", "\n  contracts:\n    continue-on-error: true\n"), catalogue, "job suppression"),
            (self.ci.replace("\n  contracts:\n", "\n  contracts:\n    if: false\n"), catalogue, "job suppression"),
            (self.ci.replace(DISPATCH, "exit 0\n          " + DISPATCH), catalogue, "prefix"),
            (self.ci, {**catalogue, "commands": []}, "catalogue command"),
            (self.ci, {**catalogue, "commands": [COMMAND[:-1] + ["test_portfolio_checks.py"]]}, "catalogue command"),
            (self.ci, {**catalogue, "commands": [COMMAND + ["||", "true"]]}, "catalogue command"),
        ]
        for source, data, message in variants:
            with self.subTest(message=message), self.assertRaisesRegex(AssertionError, message):
                require_metadata_binding(source, data)

    def test_actual_payload_guard_rejects_masking_and_wrong_cwd(self) -> None:
        require_payloads(self.ci)
        for name, command in STEPS.items():
            needle = f'run: {command} "{COMPILER}"'
            for replacement in (needle + " || true", needle + "; true", needle.replace(command, "true")):
                with self.subTest(step=name, replacement=replacement), self.assertRaisesRegex(AssertionError, "payload/header"):
                    require_payloads(self.ci.replace(needle, replacement))
        with self.assertRaisesRegex(AssertionError, "payload/header"):
            require_payloads(self.ci.replace(f"working-directory: {PACKAGE}", "working-directory: ."))
        needle = "run: " + PREFLIGHT_RUN
        for replacement in (needle + " || true", needle.replace(PREFLIGHT_RUN, "true")):
            with self.subTest(preflight=replacement), self.assertRaisesRegex(AssertionError, "preflight payload/header"):
                require_payloads(self.ci.replace(needle, replacement))
        with self.assertRaisesRegex(AssertionError, "preflight payload/header"):
            require_payloads(self.ci.replace(f"      - name: {PREFLIGHT}\n", f"      - name: {PREFLIGHT}\n        if: false\n"))
        setup = "      - name: Set up Python for model CI binding\n"
        body = (
            setup
            + "        uses: actions/setup-python@5fda3b95a4ea91299a34e894583c3862153e4b97 # v7.0.0\n"
            + "        with:\n          python-version: '3.13.17'\n"
        )
        self.assertEqual(self.ci.count(body), 1)
        preflight = f"      - name: {PREFLIGHT}\n        working-directory: .\n        run: {PREFLIGHT_RUN}\n"
        variants = (
            self.ci.replace(setup, setup + "        if: false\n"),
            self.ci.replace(setup, setup + "        continue-on-error: true\n"),
            self.ci.replace(body, body.replace("3.13.17", "3.13.16")),
            self.ci.replace(body, body.replace("@5fda3b95a4ea91299a34e894583c3862153e4b97", "@v7")),
            self.ci.replace(body, ""),
            self.ci.replace(body, body + body),
            self.ci.replace(body, "").replace(preflight, preflight + body),
            self.ci.replace(body, body.replace("        with:\n          python-version: '3.13.17'", "        with: {python-version: '3.13.17'}")),
            self.ci.replace(setup, setup + '        "if": false\n'),
            self.ci.replace(preflight, preflight + body.replace("Set up Python for model CI binding", "Override Python")),
        )
        for candidate in variants:
            with self.subTest(bootstrap=candidate != self.ci), self.assertRaisesRegex(AssertionError, "bootstrap"):
                require_payloads(candidate)
        override = (
            "      - name: Override Python\n"
            "        uses: actions/setup-python@5fda3b95a4ea91299a34e894583c3862153e4b97\n"
            "        with:\n          python-version: '3.11.0'\n"
        )
        encoded = (
            override.replace("        uses:", '        "uses":'),
            override.replace("uses: actions/setup-python@5fda3b95a4ea91299a34e894583c3862153e4b97", 'uses: "actions/setup-python@5fda3b95a4ea91299a34e894583c3862153e4b97"'),
            override.replace("        uses:", '        "\\u0075ses":'),
            '      - {name: Override Python, uses: "actions/setup-python@v7", with: {python-version: "3.11.0"}}\n',
            '      - &override\n        name: Override Python\n        "uses": actions/setup-python@v7\n        with: {python-version: "3.11.0"}\n',
            '      - <<: {uses: "actions/setup-python@v7", with: {python-version: "3.11.0"}}\n        name: Override Python\n',
            "      - name: Unknown action\n        uses: actions/setup-node@v7\n        with:\n          node-version: '20'\n",
        )
        for step_source in encoded:
            candidate = self.ci.replace(preflight, step_source + preflight)
            with self.subTest(action_profile=step_source), self.assertRaisesRegex(AssertionError, "bootstrap|step profile"):
                require_payloads(candidate)
        # Unrelated model steps remain extensible; this pins only shared setup.
        extra = self.ci.replace(preflight, preflight + "      - name: Other independent model\n        run: node other-model.mjs\n")
        require_payloads(extra)
        for filename in ("test_tf_embedding_warrant_ci_gate.py", "test_tf_warrant_ci_gate.py"):
            other = (
                "      - name: Verify TensorFlow model CI binding\n"
                "        working-directory: .\n"
                f"        run: python3 -S code/scripts/tests/{filename}\n"
            )
            require_payloads(self.ci.replace(preflight, preflight + other))
            for suffix in (" || true", "; true"):
                bad = other.replace(filename, filename + suffix)
                with self.assertRaisesRegex(AssertionError, "step profile"):
                    require_payloads(self.ci.replace(preflight, preflight + bad))

    def test_bounded_normalization_helper_environment_composes(self) -> None:
        helper = (
            "      - name: Test normalization model helper admission\n"
            "        env:\n"
            f"          NN60_WARRANT_COMPILER: {COMPILER}\n"
            "        run: node --test --experimental-test-coverage "
            "--test-coverage-include='**/normalization_model_contract.mjs' "
            "code/packages/python/ml-framework-torch/tools/test_normalization_contract.mjs\n"
        )
        marker = f"      - name: {PREFLIGHT}\n"
        require_payloads(self.ci.replace(marker, helper + marker))
        variants = (
            helper.replace("NN60_WARRANT_COMPILER", "PATH"),
            helper.replace("dist/index.js", "dist/other.js"),
            helper.replace("        run:", "          EXTRA: value\n        run:"),
            helper.replace("        env:", '        "env":'),
            helper.replace("NN60_WARRANT_COMPILER:", '"NN60_WARRANT_COMPILER":'),
            helper.replace(f"        env:\n          NN60_WARRANT_COMPILER: {COMPILER}", f'        env: {{NN60_WARRANT_COMPILER: "{COMPILER}"}}'),
            helper.replace("        env:", "        env: &helper"),
            helper.replace("        env:", "        env: *helper"),
            helper.replace("        env:", "        <<: {env: {PATH: ignored}}\n        env:"),
            helper.replace("normalization_contract.mjs", "normalization_contract.mjs || true"),
            helper.replace("node --test", "node --not-test"),
            helper.replace("Test normalization model helper admission", "Other model helper"),
            helper.replace("        run: node --test --experimental-test-coverage --test-coverage-include='**/normalization_model_contract.mjs' code/packages/python/ml-framework-torch/tools/test_normalization_contract.mjs", "        run: python3 -S code/scripts/tests/test_tf_warrant_ci_gate.py"),
        )
        for candidate in variants:
            with self.subTest(env_profile=candidate), self.assertRaisesRegex(AssertionError, "step profile|helper environment"):
                require_payloads(self.ci.replace(marker, candidate + marker))
        own = self.ci.replace(marker, marker + f"        env:\n          NN60_WARRANT_COMPILER: {COMPILER}\n")
        with self.assertRaisesRegex(AssertionError, "preflight payload/header"):
            require_payloads(own)

    @unittest.skipUnless(shutil.which("bash"), "CI uses Bash")
    def test_actual_step_shells_propagate_child_outcomes(self) -> None:
        require_payloads(self.ci)
        with tempfile.TemporaryDirectory(prefix="nn64-payload-exit-") as temp:
            node = Path(temp) / "node"
            node.write_text('#!/bin/sh\nexit "$KERAS_CI_TEST_EXIT"\n')
            node.chmod(0o700)
            for name in STEPS:
                raw = model_step(self.ci, name)
                shell = textwrap.dedent(raw.split("        run: ", 1)[1]).strip()
                shell = shell.replace("${{ github.workspace }}", str(ROOT))
                for status in (0, 1, 2, 73, 137, 143):
                    with self.subTest(step=name, status=status):
                        env = os.environ.copy()
                        env.update(PATH=temp + os.pathsep + env["PATH"], KERAS_CI_TEST_EXIT=str(status))
                        result = subprocess.run(["bash", "--noprofile", "--norc", "-e", "-o", "pipefail", "-c", shell], cwd=ROOT / PACKAGE, env=env, capture_output=True, text=True, timeout=10, check=False)
                        self.assertEqual(result.returncode, status, result.stdout + result.stderr)

    def test_stable_gate_and_always_rollup_remain_required(self) -> None:
        source = job(self.ci, GATE)
        self.assertIn("if: needs.detect.outputs.run_torch_embedding_warrant_model == 'true'", source)
        self.assertIn("node-version: '22.23.5'", source)
        rollup = job(self.ci, "ci-gate")
        self.assertIn(GATE, rollup.split("if: always()", 1)[0])
        self.assertIn("true:success|false:success|false:skipped", rollup)


if __name__ == "__main__":
    unittest.main()
