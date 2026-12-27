"""Observe the instrumenter's import-time VM bindings from an isolated CLI."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import unittest
from pathlib import Path


APP_ROOT = Path(__file__).resolve().parents[1]
INSTRUMENTER = APP_ROOT / "tests" / "instrumented_cli.py"


class InvocationObserverTests(unittest.TestCase):
    """The test recorder must not change VM exports while observing a CLI."""

    def test_help_positive_control_exits_without_artifact_work(self) -> None:
        result = subprocess.run(
            [sys.executable, "-B", "-m", "scalar_affine_vm_experiment", "--help"],
            cwd=APP_ROOT,
            env={
                "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
                "PYTHONPATH": os.environ.get("PYTHONPATH", "src"),
                "PYTHONDONTWRITEBYTECODE": "1",
                "PYTHONHASHSEED": "0",
            },
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            timeout=10,
            check=False,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("usage:", result.stdout.lower())

    def test_instrumented_help_preserves_all_vm_function_identities(self) -> None:
        child = r'''
import json
import runpy
import sys

import neural_graph_vm

names = (
    "compile_neural_graph_to_bytecode",
    "run_neural_bytecode_training_step",
    "run_neural_bytecode_forward",
)
before = {name: getattr(neural_graph_vm, name) for name in names}
sys.argv = [sys.argv[1], "--help"]
try:
    runpy.run_path(sys.argv[0], run_name="__main__")
except SystemExit as error:
    help_exit = error.code if type(error.code) is int else 0
else:
    help_exit = 0
after = {name: getattr(neural_graph_vm, name) for name in names}
changed = [name for name in names if after[name] is not before[name]]
print("NN59_VM_IDENTITY=" + json.dumps({"help_exit": help_exit, "changed": changed}), file=sys.stderr)
raise SystemExit(0)
'''
        result = subprocess.run(
            [sys.executable, "-B", "-c", child, str(INSTRUMENTER)],
            cwd=APP_ROOT,
            env={
                "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
                "PYTHONPATH": os.environ.get("PYTHONPATH", "src"),
                "PYTHONDONTWRITEBYTECODE": "1",
                "PYTHONHASHSEED": "0",
            },
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            timeout=10,
            check=False,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("usage:", result.stdout.lower())
        marker = next(
            (line.removeprefix("NN59_VM_IDENTITY=") for line in result.stderr.splitlines() if line.startswith("NN59_VM_IDENTITY=")),
            None,
        )
        self.assertIsNotNone(marker, result.stderr)
        outcome = json.loads(marker)
        self.assertEqual(outcome["help_exit"], 0)
        self.assertEqual(outcome["changed"], [])


if __name__ == "__main__":
    unittest.main()
