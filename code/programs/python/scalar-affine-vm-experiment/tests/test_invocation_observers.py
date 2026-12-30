"""Observe the instrumenter's import-time VM bindings from an isolated CLI."""

from __future__ import annotations

import json
import os
import runpy
import shutil
import subprocess
import sys
import tempfile
import unittest
from dataclasses import FrozenInstanceError
from hashlib import sha256
from itertools import product
from pathlib import Path

from instrumented_cli import make_recording_vm_operations, run_instrumented_cli
import test_public_cli as cli_tests

from scalar_affine_vm_experiment.lifecycle import (
    DEFAULT_VM_OPERATIONS,
    TRAIN_ROWS,
    RunInputs,
    TrainingRun,
    VmOperations,
    _scores,
    compact_bytes,
    expected_dataset_bytes,
    infer,
)

APP_ROOT = Path(__file__).resolve().parents[1]
REPO_ROOT = APP_ROOT.parents[3]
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


def _instrumented_identity_result(argv: list[str]) -> tuple[subprocess.CompletedProcess[str], dict[str, object]]:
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
        [sys.executable, "-B", "-c", child, *argv],
        cwd=APP_ROOT,
        env={
            "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
            **_cli_environment(),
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


def _cli_environment(log_paths: dict[str, Path] | None = None) -> dict[str, str]:
    environment = {
        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
        "PYTHONPATH": os.pathsep.join(
            (
                str(APP_ROOT / "src"),
                str(REPO_ROOT / "code/packages/python/neural-graph-vm/src"),
                str(REPO_ROOT / "code/packages/python/neural-network/src"),
                str(REPO_ROOT / "code/packages/python/multi-directed-graph/src"),
                str(REPO_ROOT / "code/packages/python/test-bootstrap/src"),
            )
        ),
        "PYTHONDONTWRITEBYTECODE": "1",
        "PYTHONHASHSEED": "0",
        "LC_ALL": "C.UTF-8",
    }
    if log_paths is not None:
        for key, path in log_paths.items():
            environment[key] = str(path)
    return environment


def _run_cli(argv: list[str], *, instrumented: bool, log_paths: dict[str, Path] | None = None) -> subprocess.CompletedProcess[str]:
    command = (
        [sys.executable, "-B", str(APP_ROOT / "tests" / "instrumented_cli.py"), *argv]
        if instrumented
        else [sys.executable, "-B", "-m", "scalar_affine_vm_experiment", *argv]
    )
    return subprocess.run(
        command,
        cwd=REPO_ROOT,
        env=_cli_environment(log_paths),
        stdin=subprocess.DEVNULL,
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
    )


def _snapshot_output(path: Path) -> dict[str, bytes]:
    return {item.name: item.read_bytes() for item in sorted(path.iterdir()) if item.is_file()}


def _remove_test_output(path: Path) -> None:
    if path.is_dir():
        shutil.rmtree(path)
    elif path.exists():
        path.unlink()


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
        result, outcome = _instrumented_identity_result(["--help"])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("usage:", result.stdout.lower())
        self.assertEqual(outcome["cli_exit"], 0)
        self.assertEqual(outcome["changed"], [])

    @unittest.skipUnless(
        cli_tests.HAS_POSIX_PINNED_FILESYSTEM,
        "end-to-end CLI execution requires POSIX pinned-directory operations",
    )
    def test_normal_instrumented_cli_preserves_all_vm_function_identities(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nn59-identity-") as directory:
            run_root = Path(directory) / "runs"
            run_root.mkdir()
            context = _inputs("identity-normal").context_raw.decode("utf-8")
            normal, normal_outcome = _instrumented_identity_result(
                ["train", "--run-root", str(run_root), "--context-json", context, "--checkpoint-at", "1"]
            )
            self.assertEqual(normal.returncode, 0, normal.stderr)
            self.assertEqual(normal_outcome["cli_exit"], 0)
            self.assertEqual(normal_outcome["changed"], [])

    def test_invalid_input_refusal_preserves_all_vm_function_identities(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nn59-invalid-identity-") as directory:
            run_root = Path(directory) / "runs"
            run_root.mkdir()
            failure, failure_outcome = _instrumented_identity_result(
                ["train", "--run-root", str(run_root), "--context-json", "not-json"]
            )
            self.assertNotEqual(failure_outcome["cli_exit"], 0)
            self.assertEqual(failure.returncode, 0, failure.stderr)
            self.assertEqual(failure_outcome["changed"], [])

    def test_two_recorders_remain_isolated_when_calls_are_interleaved(self) -> None:
        operations_a, calls_a, forwards_a, compiles_a = make_recording_vm_operations(mutate_first_target=True)
        operations_b, calls_b, forwards_b, compiles_b = make_recording_vm_operations(mutate_forward_weight=True)
        run_a = TrainingRun(_inputs("interleave-a"), vm_operations=operations_a)
        run_b = TrainingRun(_inputs("interleave-b"), vm_operations=operations_b)

        run_a.run(stop_at=1)
        run_b.run(stop_at=1)
        self.assertEqual((len(calls_a), len(calls_b)), (1, 1))
        self.assertEqual((calls_a[0]["target"], calls_b[0]["target"]), (0.0, -1.0))
        _scores(run_a.module, run_a.state, list(TRAIN_ROWS[:1]), vm_operations=operations_a)
        _scores(run_b.module, run_b.state, list(TRAIN_ROWS[:1]), vm_operations=operations_b)
        self.assertEqual((len(forwards_a), len(forwards_b)), (1, 1))
        self.assertEqual(forwards_a[0]["edges"][0]["weight"], run_a.state.parameters["weight"])
        self.assertEqual(forwards_b[0]["edges"][0]["weight"], run_b.state.parameters["weight"] + 0.5)

        run_a.run(stop_at=2)
        run_b.run(stop_at=2)
        _scores(run_b.module, run_b.state, list(TRAIN_ROWS[:1]), vm_operations=operations_b)
        _scores(run_a.module, run_a.state, list(TRAIN_ROWS[:1]), vm_operations=operations_a)
        self.assertEqual((len(calls_a), len(calls_b)), (2, 2))
        self.assertEqual((calls_a[1]["target"], calls_b[1]["target"]), (-1.0, -1.0))
        self.assertEqual((len(forwards_a), len(forwards_b)), (2, 2))
        self.assertEqual((len(compiles_a), len(compiles_b)), (2, 2))
        self.assertIsNot(operations_a, operations_b)
        self.assertIsNot(calls_a, calls_b)
        self.assertEqual(forwards_a[1]["edges"][0]["weight"], run_a.state.parameters["weight"])
        self.assertEqual(forwards_b[1]["edges"][0]["weight"], run_b.state.parameters["weight"] + 0.5)

    def test_instrumenter_wrapper_and_explicit_log_sinks(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nn59-wrapper-logs-") as directory:
            root = Path(directory)
            paths = {
                "NN59_TEST_ORIGIN_LOG": str(root / "origins.json"),
                "NN59_TEST_STEP_LOG": str(root / "steps.json"),
                "NN59_TEST_COMPILE_LOG": str(root / "compiles.json"),
                "NN59_TEST_FORWARD_LOG": str(root / "forwards.json"),
            }
            self.assertEqual(run_instrumented_cli(["--help"], log_paths=paths), 0)
            for name in ("steps", "compiles", "forwards"):
                self.assertEqual(json.loads((root / f"{name}.json").read_text(encoding="utf-8")), [])
            origin_rows = json.loads((root / "origins.json").read_text(encoding="utf-8"))
            self.assertTrue(origin_rows)
            self.assertTrue(all(set(row) == {"module", "file", "sha256"} for row in origin_rows))
            self.assertEqual(run_instrumented_cli(["--help"], log_paths={}), 0)
            with self.assertRaises(SystemExit) as entrypoint_exit:
                runpy.run_path(str(APP_ROOT / "tests" / "instrumented_cli.py"), run_name="__main__")
            self.assertEqual(entrypoint_exit.exception.code, 2)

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

    @unittest.skipUnless(
        cli_tests.HAS_POSIX_PINNED_FILESYSTEM,
        "end-to-end CLI execution requires POSIX pinned-directory operations",
    )
    def test_default_and_instrumented_cli_processes_match_and_emit_exact_logs(self) -> None:
        with tempfile.TemporaryDirectory(prefix="nn59-cli-parity-") as directory:
            root = Path(directory)
            run_root = root / "runs"
            run_root.mkdir()

            def paired_run(argv: list[str], output_path: Path, label: str) -> tuple[dict[str, bytes], dict[str, list[dict[str, object]]]]:
                logs = {
                    "steps": root / f"{label}-steps.json",
                    "compiles": root / f"{label}-compiles.json",
                    "forwards": root / f"{label}-forwards.json",
                    "origins": root / f"{label}-origins.json",
                }
                for log_path in logs.values():
                    self.assertFalse(log_path.exists())
                default = _run_cli(argv, instrumented=False)
                self.assertEqual(default.returncode, 0, default.stderr)
                default_files = _snapshot_output(output_path)
                self.assertTrue(default_files)
                self.assertTrue(all(not path.exists() for path in logs.values()))

                _remove_test_output(output_path)
                instrumented = _run_cli(
                    argv,
                    instrumented=True,
                    log_paths={
                        "NN59_TEST_STEP_LOG": logs["steps"],
                        "NN59_TEST_COMPILE_LOG": logs["compiles"],
                        "NN59_TEST_FORWARD_LOG": logs["forwards"],
                        "NN59_TEST_ORIGIN_LOG": logs["origins"],
                    },
                )
                recorded_files = _snapshot_output(output_path)
                self.assertEqual((instrumented.returncode, instrumented.stdout, instrumented.stderr),
                                 (default.returncode, default.stdout, default.stderr))
                self.assertEqual(recorded_files, default_files)
                records = {name: json.loads(path.read_text(encoding="utf-8")) for name, path in logs.items()}
                self.assertTrue(all(type(value) is list for value in records.values()))
                return recorded_files, records

            train_id = "cli-prefix"
            train_context = _inputs(train_id).context_raw.decode("utf-8")
            train_argv = ["train", "--run-root", str(run_root), "--context-json", train_context, "--checkpoint-at", "3"]
            _, train_logs = paired_run(train_argv, run_root / train_id, "train")
            self.assertEqual((len(train_logs["steps"]), len(train_logs["compiles"]), len(train_logs["forwards"])), (3, 0, 0))

            resume_id = "cli-resume"
            resume_context = _inputs(resume_id).context_raw.decode("utf-8")
            resume_argv = ["resume", "--run-root", str(run_root), "--source-run-id", train_id, "--context-json", resume_context]
            _, resume_logs = paired_run(resume_argv, run_root / resume_id, "resume")
            self.assertEqual((len(resume_logs["steps"]), len(resume_logs["compiles"]), len(resume_logs["forwards"])), (397, 4, 10))

            bundle_root = run_root / resume_id
            infer_parent = root / "inference-parent"
            infer_parent.mkdir()
            infer_root = infer_parent / "result"
            inventory_sha = sha256((bundle_root / "inventory.json").read_bytes()).hexdigest()
            infer_argv = [
                "infer", "--bundle-root", str(bundle_root), "--input-file", str(bundle_root / "inference-input.json"),
                "--output-root", str(infer_root), "--expected-inventory-sha256", inventory_sha,
            ]
            _, infer_logs = paired_run(infer_argv, infer_root, "infer")
            self.assertEqual((len(infer_logs["steps"]), len(infer_logs["compiles"]), len(infer_logs["forwards"])), (0, 1, 2))

            expected_keys = {
                "steps": {
                    "sequence_id", "sample_index", "x", "target", "prediction", "loss",
                    "before_next_sample_index", "before_parameters", "after_next_sample_index", "after_parameters",
                },
                "compiles": {"magic", "version", "model_id", "training_version", "edges", "opcodes"},
                "forwards": {"model_id", "training_version", "inputs", "outputs", "edges", "opcodes"},
                "origins": {"module", "file", "sha256"},
            }
            expected_origin_bindings = (
                (
                    "multi_directed_graph",
                    "code/packages/python/multi-directed-graph/src/multi_directed_graph/__init__.py",
                    "2831aae360fa231bbdf42516c641d76abf2ecc9afb82fb76a7972d6c3934ab7b",
                ),
                (
                    "multi_directed_graph.multi_directed_graph",
                    "code/packages/python/multi-directed-graph/src/multi_directed_graph/multi_directed_graph.py",
                    "f7897fcadd4383a794ee94cb5009b103761cd15407b1616336d90680724c75ff",
                ),
                (
                    "neural_graph_vm",
                    "code/packages/python/neural-graph-vm/src/neural_graph_vm/__init__.py",
                    "c2e1873c68aa352c430ea844e8155d411a7b60e71acc5ec13193c22cca7e7be6",
                ),
                (
                    "neural_network",
                    "code/packages/python/neural-network/src/neural_network/__init__.py",
                    "ea3f7c277d04d38b70fdd015b2a432342b82831ae2e0fc90cd56a5bf4d0df4e3",
                ),
                (
                    "scalar_affine_vm_experiment",
                    "code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/__init__.py",
                    "205ee9cc5ec300ba7c6127d08a2a75af6196a1f44cea32765193df8f49c52ea1",
                ),
                (
                    "scalar_affine_vm_experiment.cli",
                    "code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/cli.py",
                    "ece60365bb081c49099bc13bcf49c56bae70be26a2c1bb5ea6e3edae533de00a",
                ),
                (
                    "scalar_affine_vm_experiment.lifecycle",
                    "code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/lifecycle.py",
                    "b1dedd15ccc189933ac67a1df7d8e93ccfcb5573db7dc57f25342107195dad4d",
                ),
            )
            expected_origins = [
                {"module": module, "file": str(REPO_ROOT / path), "sha256": digest}
                for module, path, digest in expected_origin_bindings
            ]
            for label, records in (("train", train_logs), ("resume", resume_logs), ("infer", infer_logs)):
                for log_name, rows in records.items():
                    if log_name == "origins":
                        self.assertEqual(rows, expected_origins, f"{label} origin bindings differ")
                    else:
                        self.assertTrue(all(set(row) == expected_keys[log_name] for row in rows))


if __name__ == "__main__":
    unittest.main()
