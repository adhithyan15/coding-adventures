"""NN59 adopts two distinct bounded suites in the already-required model job."""
from __future__ import annotations

import json
import os
import shlex
import subprocess
import tempfile
import unittest
from pathlib import Path

from test_nn58_warrant_ci_gate import model_command_steps

ROOT = Path(__file__).resolve().parents[3]
PREFIX = "code/programs/python/scalar-affine-vm-experiment/"
COMPILER = "${{ github.workspace }}/code/packages/typescript/warrant-compiler/dist/index.js"
COMMANDS = {
    "Validate NN59 lifecycle Warrant model": 'node tests/validate_warrant.mjs "' + COMPILER + '"',
    "Test NN59 lifecycle model admission": "node --experimental-test-coverage --test-coverage-include='**/tests/warrant_admission.mjs' tests/test_warrant_admission.mjs \"" + COMPILER + '\"',
    "Validate NN59 release descriptor Warrant model": 'node tests/validate_release_warrant.mjs "' + COMPILER + '"',
    "Test NN59 release model admission": "node --experimental-test-coverage --test-coverage-include='**/tests/release_warrant_admission.mjs' tests/test_release_warrant_admission.mjs \"" + COMPILER + '\"',
}
MODEL_INPUTS = tuple(PREFIX + suffix for suffix in (
    "scalar-affine-vm-experiment.warrant", "release-descriptor.warrant",
    "tests/validate_warrant.mjs", "tests/warrant_admission.mjs", "tests/test_warrant_admission.mjs",
    "tests/validate_release_warrant.mjs", "tests/release_warrant_admission.mjs", "tests/test_release_warrant_admission.mjs",
))
INPUTS = (*MODEL_INPUTS,
    "code/specs/NN59-scalar-affine-vm-experiment.md",
    "code/scripts/tests/test_nn59_warrant_ci_gate.py",
    "code/scripts/portfolio_checks.d/nn59-warrant-ci-guard.json",
    "code/programs/go/build-tool/internal/cigates/nn59_warrant_test.go",
    "code/scripts/tests/test_nn58_warrant_ci_gate.py",
    "code/scripts/tests/test_torch_embedding_warrant_ci_gate.py",
    "code/scripts/tests/test_portfolio_checks.py", "code/scripts/portfolio_checks.py",
    "code/scripts/tests/test_ci_metadata_consumer_split.py",
)


def admit_nn59_steps(source: str) -> list[dict]:
    """Reuse the reviewed finite scalar observer; require our exact four bindings.

    Unknown YAML representations require review. A Node command's spelling is
    not a proof of its results: production executes the actual strict runners.
    """
    steps = model_command_steps(source)
    owned = [step for step in steps if step["name"] in COMMANDS]
    if [step["name"] for step in owned] != list(COMMANDS):
        raise AssertionError("NN59 requires four unique ordered named payloads")
    for step in owned:
        if (step["run"] != COMMANDS[step["name"]]
                or step.get("working-directory") != PREFIX.rstrip("/") or step["env"]):
            raise AssertionError("NN59 requires exact command/cwd/compiler and no environment")
    return owned


class NN59WarrantCI(unittest.TestCase):
    def test_consumed_paths_select_existing_gate(self):
        data = json.loads((ROOT / "code/specs/data/ci-gates.json").read_text())
        gate = data["gates"]["torch-embedding-warrant-model"]
        self.assertEqual(gate["packages"], ["typescript/warrant-compiler"])
        self.assertEqual(len(gate["paths"]), len(set(gate["paths"])))
        for path in INPUTS:
            with self.subTest(path=path):
                self.assertIn(path, gate["paths"], "missing NN59 consumed selector input")

    def test_actual_selected_job_has_all_four_named_payloads(self):
        admit_nn59_steps((ROOT / ".github/workflows/ci.yml").read_text())

    def test_payload_mutations_reject_at_the_owned_binding(self):
        source = (ROOT / ".github/workflows/ci.yml").read_text()
        admit_nn59_steps(source)
        for name, command in COMMANDS.items():
            marker = "      - name: " + name + "\n"
            block = marker + "        working-directory: " + PREFIX.rstrip("/") + "\n        run: " + command + "\n"
            self.assertEqual(source.count(block), 1)
            controls = {
                "missing": source.replace(block, ""), "duplicate": source.replace(block, block + block),
                "renamed": source.replace(marker, marker.replace(name, "Removed NN59 payload")),
                "conditional": source.replace(marker, marker + "        if: false\n"),
                "suppressed": source.replace(marker, marker + "        continue-on-error: true\n"),
                "masked": source.replace("        run: " + command, "        run: " + command + " || true"),
                "sequence": source.replace("        run: " + command, "        run: " + command + "; true"),
                "cwd": source.replace(block, block.replace(PREFIX.rstrip("/"), ".", 1)),
                "compiler": source.replace(block, block.replace(COMPILER, "wrong/index.js")),
                "extra env": source.replace(marker, marker + "        env:\n          PATH: untrusted\n"),
                "quoted key": source.replace(block, block.replace("        run:", "        'run':")),
                "flow": source.replace(block, marker + "        run: { hidden: true }\n"),
            }
            for label, changed in controls.items():
                with self.subTest(name=name, control=label), self.assertRaises(AssertionError):
                    admit_nn59_steps(changed)

    def test_foreign_steps_and_canonical_environments_remain_admitted(self):
        source = (ROOT / ".github/workflows/ci.yml").read_text()
        extra = "      - name: Independent future model\n        run: node independent-model.mjs\n"
        self.assertEqual(len(admit_nn59_steps(source.replace("      - name: Validate NN59 lifecycle Warrant model\n", extra + "      - name: Validate NN59 lifecycle Warrant model\n"))), 4)
        parsed = model_command_steps(source)
        for name in ("Validate Torch embedding Warrant model", "Validate normalization Warrant model", "Validate NN58 scalar VM Warrant model"):
            self.assertEqual(sum(step["name"] == name for step in parsed), 1)
        self.assertEqual(sum("npm ci --ignore-scripts" in s["run"] for s in parsed), 1)
        self.assertEqual(sum("npm run build" in s["run"] for s in parsed), 1)

    def test_actual_owned_shell_propagates_every_child_exit(self):
        steps = admit_nn59_steps((ROOT / ".github/workflows/ci.yml").read_text())
        with tempfile.TemporaryDirectory(prefix="nn59-ci-shell-") as temp:
            directory = Path(temp)
            node = directory / "node"
            node.write_text('#!/bin/sh\nprintf "%s|%s\\n" "$PWD" "$*" >> "$TRACE"\ncase "$*" in *"$REJECT"*) test "$REJECT" = NONE || exit "$FAIL_STATUS";; esac\n')
            node.chmod(0o755)
            commands = ["(cd " + shlex.quote(str(ROOT / step["working-directory"])) + " && " + step["run"].replace(COMPILER, str(directory / "compiler.js")) + ")" for step in steps]
            script = "set -e\n" + "\n".join(commands)
            scripts = ["validate_warrant.mjs", "test_warrant_admission.mjs", "validate_release_warrant.mjs", "test_release_warrant_admission.mjs"]
            for reject in ["NONE", *scripts]:
                for status in ([0] if reject == "NONE" else [1, 2, 17, 137, 143]):
                    trace = directory / "trace"
                    trace.write_text("")
                    env = {**os.environ, "PATH": str(directory) + os.pathsep + os.defpath, "TRACE": str(trace), "REJECT": reject, "FAIL_STATUS": str(status)}
                    result = subprocess.run(["bash", "--noprofile", "--norc", "-c", script], env=env, capture_output=True, text=True, check=False, timeout=10)
                    self.assertEqual(result.returncode, status, result.stderr)
                    rows = trace.read_text().splitlines()
                    self.assertEqual(len(rows), 4 if reject == "NONE" else scripts.index(reject) + 1)
                    self.assertTrue(all(row.startswith(str(ROOT / PREFIX) + "|") for row in rows))
                    self.assertTrue(all(str(directory / "compiler.js") in row for row in rows))


if __name__ == "__main__":
    unittest.main()
