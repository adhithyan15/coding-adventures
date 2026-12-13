"""End-to-end public CLI contract tests for the NN59 lifecycle."""

from __future__ import annotations

import hashlib
import json
import os
import platform
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest
from fractions import Fraction
from pathlib import Path

APP_ROOT = Path(__file__).resolve().parents[1]
REPO_ROOT = Path(__file__).resolve().parents[5]
TEST_ROOT = APP_ROOT / "tests"
STEP_ORDER = ((-2, -1), (-1, -1), (1, 1), (2, 1))
TRAIN_ROWS = tuple((float(x), float(target)) for x, target in STEP_ORDER)
VALIDATION_ROWS = ((-3.0, -1.0), (3.0, 1.0))
TEST_ROWS = ((-4.0, -1.0), (4.0, 1.0))


def _source_inventory() -> list[dict[str, str]]:
    paths = {
        "code/datasets/scalar-threshold-v1/generate.py",
        "code/packages/python/neural-graph-vm/src/neural_graph_vm/__init__.py",
        "code/packages/python/neural-network/src/neural_network/__init__.py",
        "code/packages/python/multi-directed-graph/src/multi_directed_graph/__init__.py",
        "code/packages/python/multi-directed-graph/src/multi_directed_graph/multi_directed_graph.py",
    }
    app_src = APP_ROOT / "src"
    if app_src.exists():
        paths.update(
            path.relative_to(REPO_ROOT).as_posix()
            for path in app_src.rglob("*.py")
            if "__pycache__" not in path.parts
        )
    if not any(path.startswith("code/programs/python/scalar-affine-vm-experiment/src/") for path in paths):
        paths.add("code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/__main__.py")

    result: list[dict[str, str]] = []
    for relative in sorted(paths):
        path = REPO_ROOT / relative
        digest = hashlib.sha256(path.read_bytes()).hexdigest() if path.is_file() else "0" * 64
        result.append({"path": relative, "sha256": digest})
    return result


def _package_inventory() -> list[dict[str, str]]:
    package_roots = (
        APP_ROOT,
        REPO_ROOT / "code/packages/python/neural-graph-vm",
        REPO_ROOT / "code/packages/python/neural-network",
        REPO_ROOT / "code/packages/python/multi-directed-graph",
    )
    packages: list[dict[str, str]] = []
    for root in package_roots:
        metadata = root / "pyproject.toml"
        if metadata.is_file():
            project = tomllib.loads(metadata.read_text(encoding="utf-8"))["project"]
            packages.append({"name": project["name"], "version": project["version"]})
        elif root == APP_ROOT:
            packages.append({"name": "scalar-affine-vm-experiment", "version": "0.1.0"})
    return sorted(packages, key=lambda item: item["name"])


def _context(run_id: str) -> str:
    document = {
        "format": "NN59-context-v1",
        "run_id": run_id,
        "source_revision": "0" * 40,
        "source_files": _source_inventory(),
        "runtime": f"Python {sys.version_info.major}.{sys.version_info.minor}.{sys.version_info.micro}",
        "packages": _package_inventory(),
        "platform": f"{sys.platform}-{platform.machine()}",
    }
    encoded = json.dumps(document, separators=(",", ":"), ensure_ascii=True)
    if len(encoded.encode("utf-8")) > 4096:
        raise AssertionError("test context exceeds the NN59 context limit")
    return encoded


def _environment() -> dict[str, str]:
    env = os.environ.copy()
    source_paths = (
        APP_ROOT / "src",
        REPO_ROOT / "code/packages/python/neural-graph-vm/src",
        REPO_ROOT / "code/packages/python/neural-network/src",
        REPO_ROOT / "code/packages/python/multi-directed-graph/src",
        REPO_ROOT / "code/packages/python/test-bootstrap/src",
    )
    prior = env.get("PYTHONPATH")
    env["PYTHONPATH"] = os.pathsep.join(
        [*(str(path) for path in source_paths), *([prior] if prior else [])]
    )
    return env


def _fraction_state(steps: int) -> tuple[Fraction, Fraction]:
    weight = Fraction(0)
    bias = Fraction(0)
    learning_rate = Fraction(1, 100)
    for step in range(steps):
        x_raw, target_raw = STEP_ORDER[step % len(STEP_ORDER)]
        x, target = Fraction(x_raw), Fraction(target_raw)
        residual = weight * x + bias - target
        derivative = 2 * residual
        weight -= learning_rate * derivative * x
        bias -= learning_rate * derivative
    return weight, bias


def _metrics(weight: Fraction, bias: Fraction, rows: tuple[tuple[float, float], ...]) -> dict[str, float | int]:
    squared_error = Fraction(0)
    counts = {"true_negative": 0, "false_positive": 0, "false_negative": 0, "true_positive": 0}
    for x_raw, target_raw in rows:
        x, target = Fraction(str(x_raw)), Fraction(str(target_raw))
        score = weight * x + bias
        squared_error += (score - target) ** 2
        prediction = 1 if score >= 0 else -1
        if target == -1 and prediction == -1:
            counts["true_negative"] += 1
        elif target == -1:
            counts["false_positive"] += 1
        elif prediction == -1:
            counts["false_negative"] += 1
        else:
            counts["true_positive"] += 1
    count = len(rows)
    correct = counts["true_negative"] + counts["true_positive"]
    return {
        "row_count": count,
        "mean_squared_error": float(squared_error / count),
        "accuracy": correct / count,
        **counts,
    }


class PublicLifecycleCliTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory(prefix="nn59-cli-")
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.run_root = self.root / "runs"
        self.run_root.mkdir()

    def _invoke(
        self,
        argv: list[str],
        *,
        instrumented: bool = False,
        mutate_first_target: bool = False,
    ) -> tuple[subprocess.CompletedProcess[str], list[dict[str, object]]]:
        env = _environment()
        step_log = self.root / f"steps-{len(list(self.root.glob('steps-*.json')))}.json"
        env["NN59_TEST_STEP_LOG"] = str(step_log)
        if mutate_first_target:
            env["NN59_TEST_MUTATE_FIRST_TARGET"] = "1"
        command = (
            [sys.executable, str(TEST_ROOT / "instrumented_cli.py"), *argv]
            if instrumented
            else [sys.executable, "-m", "scalar_affine_vm_experiment", *argv]
        )
        result = subprocess.run(
            command,
            cwd=REPO_ROOT,
            env=env,
            text=True,
            capture_output=True,
            check=False,
            timeout=60,
        )
        calls = json.loads(step_log.read_text(encoding="utf-8")) if step_log.exists() else []
        return result, calls

    def _assert_metrics_match(self, actual: dict[str, object], expected: dict[str, float | int]) -> None:
        self.assertEqual(actual["row_count"], expected["row_count"])
        for name in ("true_negative", "false_positive", "false_negative", "true_positive"):
            self.assertEqual(actual[name], expected[name])
        for name in ("mean_squared_error", "accuracy"):
            self.assertAlmostEqual(float(actual[name]), float(expected[name]), delta=1e-12)

    def _require_success(self, result: subprocess.CompletedProcess[str], action: str) -> None:
        self.assertEqual(
            result.returncode,
            0,
            f"public CLI {action} failed (exit {result.returncode})\n"
            f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}",
        )

    def _train(self, run_id: str, *extra: str, instrumented: bool = False, mutant: bool = False):
        args = [
            "train",
            "--run-root",
            str(self.run_root),
            "--context-json",
            _context(run_id),
            *extra,
        ]
        return self._invoke(args, instrumented=instrumented, mutate_first_target=mutant)

    def test_train_resume_and_offline_inference_match_independent_oracles(self) -> None:
        full_result, calls = self._train("full-run", instrumented=True)
        self._require_success(full_result, "train")
        full_dir = self.run_root / "full-run"
        receipt = json.loads((full_dir / "run_receipt.json").read_text(encoding="utf-8"))
        state_bytes = (full_dir / "vm-state.json").read_bytes()
        state = json.loads(state_bytes)
        weight, bias = _fraction_state(400)

        self.assertEqual(receipt["status"], "complete")
        self.assertEqual(receipt["training_steps"], 400)
        self.assertEqual(receipt["next_step"], 400)
        self.assertEqual(len(receipt["training_curve"]), 100)
        self.assertEqual(receipt["training_curve"][0]["pre_update_metrics"]["accuracy"], 0.75)
        self.assertEqual(receipt["baseline"]["fitted_class"], -1)
        self.assertEqual(receipt["baseline"]["test"]["accuracy"], 0.5)
        self.assertTrue(receipt["acceptance"]["passed"])
        self.assertAlmostEqual(state["parameters"]["weight"], float(weight), delta=1e-12)
        self.assertAlmostEqual(state["parameters"]["bias"], float(bias), delta=1e-12)
        self._assert_metrics_match(receipt["train_metrics"], _metrics(weight, bias, TRAIN_ROWS))
        self._assert_metrics_match(receipt["test_metrics"], _metrics(weight, bias, TEST_ROWS))
        self.assertEqual(len(calls), 400)
        for index, call in enumerate(calls):
            x, target = STEP_ORDER[index % 4]
            self.assertEqual(call["sample_index"], index)
            self.assertEqual(call["sequence_id"], receipt["sequence_id"])
            self.assertEqual(call["x"], float(x))
            self.assertEqual(call["target"], float(target))

        checkpoint_result, _ = self._train("checkpoint-137", "--checkpoint-at", "137")
        self._require_success(checkpoint_result, "train --checkpoint-at 137")
        source_dir = self.run_root / "checkpoint-137"
        checkpoint = json.loads((source_dir / "resume-checkpoint.json").read_text(encoding="utf-8"))
        self.assertFalse((source_dir / "run_receipt.json").exists())
        self.assertEqual(checkpoint["next_step"], 137)
        self.assertEqual(len(checkpoint["completed_epoch_prefix"]), 34)
        self.assertEqual(checkpoint["partial_epoch_accumulator"]["sample_count"], 1)

        resumed_context = _context("resumed-run")
        resume_result, _ = self._invoke(
            [
                "resume",
                "--run-root",
                str(self.run_root),
                "--source-run-id",
                "checkpoint-137",
                "--context-json",
                resumed_context,
            ]
        )
        self._require_success(resume_result, "resume")
        resumed_dir = self.run_root / "resumed-run"
        resumed_receipt = json.loads((resumed_dir / "run_receipt.json").read_text(encoding="utf-8"))
        self.assertEqual(resumed_receipt["training_curve"], receipt["training_curve"])
        self.assertEqual(resumed_receipt["train_metrics"], receipt["train_metrics"])
        self.assertEqual((resumed_dir / "vm-state.json").read_bytes(), state_bytes)

        inference_input = self.root / "inference-input.json"
        inference_input.write_text(
            json.dumps(
                {
                    "format": "NN59-inference-input-v1",
                    "rows": [{"id": "probe-negative", "x": -3}, {"id": "probe-positive", "x": 3}],
                },
                separators=(",", ":"),
                ensure_ascii=True,
            ),
            encoding="utf-8",
        )
        inventory_bytes = (full_dir / "inventory.json").read_bytes()
        expected_inventory = hashlib.sha256(inventory_bytes).hexdigest()
        inference_root = self.root / "inference-results"
        infer_result, _ = self._invoke(
            [
                "infer",
                "--bundle-root",
                str(full_dir),
                "--input-file",
                str(inference_input),
                "--output-root",
                str(inference_root),
                "--expected-inventory-sha256",
                expected_inventory,
            ]
        )
        self._require_success(infer_result, "infer")
        output = json.loads((inference_root / "inference-output.json").read_text(encoding="utf-8"))
        for result, x in zip(output["results"], (-3, 3), strict=True):
            score = weight * x + bias
            self.assertAlmostEqual(result["score"], float(score), delta=1e-12)
            self.assertEqual(result["prediction"], 1 if score >= 0 else -1)

        damaged_bundle = self.root / "damaged-bundle"
        damaged_bundle.mkdir()
        for name in ("graph.json", "vm-state.json", "inventory.json"):
            shutil.copyfile(full_dir / name, damaged_bundle / name)
        with (damaged_bundle / "vm-state.json").open("ab") as stream:
            stream.write(b" ")
        rejected_root = self.root / "rejected-results"
        rejected, _ = self._invoke(
            [
                "infer",
                "--bundle-root",
                str(damaged_bundle),
                "--input-file",
                str(inference_input),
                "--output-root",
                str(rejected_root),
                "--expected-inventory-sha256",
                expected_inventory,
            ]
        )
        self.assertNotEqual(rejected.returncode, 0, rejected.stdout + rejected.stderr)
        self.assertFalse((rejected_root / "inference-output.json").exists())

    def test_wrong_vm_target_mutant_fails_the_independent_state_oracle(self) -> None:
        result, calls = self._train("mutant-run", instrumented=True, mutant=True)
        self._require_success(result, "mutated train")
        self.assertEqual(calls[0]["target"], 0.0)
        mutant_state = json.loads(
            (self.run_root / "mutant-run" / "vm-state.json").read_text(encoding="utf-8")
        )
        expected_weight, expected_bias = _fraction_state(400)
        self.assertNotAlmostEqual(
            mutant_state["parameters"]["weight"], float(expected_weight), delta=1e-12
        )
        self.assertNotAlmostEqual(
            mutant_state["parameters"]["bias"], float(expected_bias), delta=1e-12
        )


if __name__ == "__main__":
    unittest.main()
