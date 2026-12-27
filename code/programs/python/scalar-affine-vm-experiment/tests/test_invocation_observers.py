"""Observe the instrumenter's import-time VM bindings from an isolated CLI."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import unittest
from dataclasses import FrozenInstanceError
from hashlib import sha256
from itertools import product
from pathlib import Path

from instrumented_cli import make_recording_vm_operations

from scalar_affine_vm_experiment.lifecycle import (
    DEFAULT_VM_OPERATIONS,
    RunInputs,
    TrainingRun,
    VmOperations,
    compact_bytes,
    expected_dataset_bytes,
    infer,
)

APP_ROOT = Path(__file__).resolve().parents[1]
REPO_ROOT = APP_ROOT.parents[5]
SOURCE_PATHS = tuple(
    sorted(
        (
            "code/datasets/scalar-threshold-v1/generate.py",
            "code/packages/python/neural-graph-vm/src/neural_graph_vm/__init__.py",
            "code/packages/python/neural-network/src/neural_network/__init__.py",
            "code/packages/python/multi-directed-graph/src/multi_directed_graph/__init__.py",
            "code/packages/python/multi-directed-graph/src/multi_directed_graph/multi_directed_graph.py",
            *(
                "code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/" + name
                for name in ("__init__.py", "__main__.py", "cli.py", "lifecycle.py")
            ),
        )
    )
)


def _inputs(run_id: str) -> RunInputs:
    """Use the fixed byte fixtures and a minimal valid, independent context."""
    context = compact_bytes(
        {
            "format": "NN59-context-v1",
            "run_id": run_id,
            "source_revision": "0" * 40,
            "source_files": [{"path": path, "sha256": "0" * 64} for path in SOURCE_PATHS],
            "runtime": "test",
            "packages": [{"name": "fixture", "version": "1"}],
            "platform": "test",
        }
    )
    return RunInputs(
        expected_dataset_bytes(),
        (APP_ROOT / "run-config.json").read_bytes(),
        (APP_ROOT / "graph.json").read_bytes(),
        context,
    )


def _instrumented_help_result() -> tuple[subprocess.CompletedProcess[str], dict[str, object]]:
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
try:
    runpy.run_path("tests/instrumented_cli.py", run_name="__main__")
except SystemExit as error:
    cli_exit = error.code if type(error.code) is int else 0
else:
    cli_exit = 0
after = {name: getattr(neural_graph_vm, name) for name in names}
changed = [name for name in names if after[name] is not before[name]]
print("NN59_VM_IDENTITY=" + json.dumps({"cli_exit": cli_exit, "changed": changed}), file=sys.stderr)
raise SystemExit(0)
'''
    result = subprocess.run(
        [sys.executable, "-B", "-c", child, "--help"],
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
    marker = next(
        (line.removeprefix("NN59_VM_IDENTITY=") for line in result.stderr.splitlines() if line.startswith("NN59_VM_IDENTITY=")),
        None,
    )
    if marker is None:
        return result, {}
    return result, json.loads(marker)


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
        result, outcome = _instrumented_help_result()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("usage:", result.stdout.lower())
        self.assertEqual(outcome["cli_exit"], 0)
        self.assertEqual(outcome["changed"], [])

    def test_recorders_are_frozen_and_isolate_all_option_combinations(self) -> None:
        observations: dict[
            tuple[bool, bool, bool],
            tuple[list[dict[str, object]], list[dict[str, object]], list[dict[str, object]], float],
        ] = {}
        operation_values: list[VmOperations] = []
        for index, options in enumerate(product((False, True), repeat=3)):
            mutate_target, mutate_forward, mutate_update = options
            operations, calls, forwards, compilations = make_recording_vm_operations(
                mutate_first_target=mutate_target,
                mutate_forward_weight=mutate_forward,
                mutate_first_update=mutate_update,
            )
            operation_values.append(operations)
            run = TrainingRun(_inputs(f"option-{index}"), vm_operations=operations)
            run.run()
            observations[options] = (calls, forwards, compilations, run.state.parameters["weight"])
            self.assertEqual(len(calls), 400)
            self.assertEqual(len(compilations), 4)
            self.assertEqual(len(forwards), 10)
            self.assertEqual(calls[0]["target"], 0.0 if mutate_target else -1.0)
            after_weight = run.state.parameters["weight"]
            observed_weight = forwards[0]["edges"][0]["weight"]
            self.assertEqual(observed_weight, after_weight + (0.5 if mutate_forward else 0.0))

        self.assertEqual(len({id(operations) for operations in operation_values}), 8)
        self.assertEqual(len({id(operations.training_step) for operations in operation_values}), 8)
        for mutate_target, mutate_forward in product((False, True), repeat=2):
            calls, _, _, _ = observations[(mutate_target, mutate_forward, False)]
            updated_calls, updated_forwards, _, final_weight = observations[(mutate_target, mutate_forward, True)]
            self.assertAlmostEqual(
                updated_calls[0]["after_parameters"]["weight"],
                calls[0]["after_parameters"]["weight"] + 0.125,
            )
            self.assertEqual(updated_forwards[0]["edges"][0]["weight"], final_weight + (0.5 if mutate_forward else 0.0))
        with self.assertRaises(FrozenInstanceError):
            operation_values[0].forward = DEFAULT_VM_OPERATIONS.forward

    def test_default_and_recorded_train_resume_and_infer_bytes_match(self) -> None:
        inputs = _inputs("byte-parity")
        default_prefix = TrainingRun(inputs).run(stop_at=3)
        prefix_operations, prefix_calls, _, _ = make_recording_vm_operations()
        recorded_prefix = TrainingRun(inputs, vm_operations=prefix_operations).run(stop_at=3)
        self.assertEqual(default_prefix, recorded_prefix)
        self.assertEqual(len(prefix_calls), 3)

        default_resume = TrainingRun(inputs, default_prefix["resume-checkpoint.json"]).run()
        resume_operations, resume_calls, _, _ = make_recording_vm_operations()
        recorded_resume = TrainingRun(
            inputs,
            recorded_prefix["resume-checkpoint.json"],
            vm_operations=resume_operations,
        ).run()
        self.assertEqual(default_resume, recorded_resume)
        self.assertEqual(len(resume_calls), 397)
        bundle_names = ("graph.json", "vm-state.json", "inventory.json")
        bundle = {name: default_resume[name] for name in bundle_names}
        inventory_sha = sha256(bundle["inventory.json"]).hexdigest()
        inference_input = default_resume["inference-input.json"]
        expected = infer(bundle, inference_input, inventory_sha)
        inference_operations, _, _, inference_compilations = make_recording_vm_operations()
        actual = infer(bundle, inference_input, inventory_sha, vm_operations=inference_operations)
        self.assertEqual(actual, expected)
        self.assertEqual(len(inference_compilations), 1)


if __name__ == "__main__":
    unittest.main()
