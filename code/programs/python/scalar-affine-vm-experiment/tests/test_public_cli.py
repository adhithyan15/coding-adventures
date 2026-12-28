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
from collections.abc import Callable
from dataclasses import dataclass
from fractions import Fraction
from pathlib import Path

from fixture_path_support import trusted_temporary_root

from scalar_affine_vm_experiment.lifecycle import compact_bytes

APP_ROOT = Path(__file__).resolve().parents[1]
REPO_ROOT = Path(__file__).resolve().parents[5]
TEST_ROOT = APP_ROOT / "tests"
STEP_ORDER = ((-2, -1), (-1, -1), (1, 1), (2, 1))
TRAIN_ROWS = tuple((float(x), float(target)) for x, target in STEP_ORDER)
VALIDATION_ROWS = ((-3.0, -1.0), (3.0, 1.0))
TEST_ROWS = ((-4.0, -1.0), (4.0, 1.0))
HAS_POSIX_PINNED_FILESYSTEM = (
    os.name == "posix"
    and hasattr(os, "O_DIRECTORY")
    and hasattr(os, "O_NOFOLLOW")
    and hasattr(os, "supports_dir_fd")
    and all(operation in os.supports_dir_fd for operation in (os.open, os.stat, os.link, os.unlink, os.mkdir))
)


@dataclass(frozen=True)
class InstalledCliProfile:
    """Explicit test-controller bindings, never an application service grant.

    Source inventories still come from the tracked tests. The caller independently
    verifies the installed wheels, module origins and real source revision before
    injecting this profile. Its raw captures are separate from v1 admission.
    """

    executable: Path
    cwd: Path
    inputs: tuple[Path, Path, Path]
    source_revision: str
    runtime: str
    captures: Path

    def __post_init__(self) -> None:
        if not all(path.is_absolute() for path in (self.executable, self.cwd, *self.inputs, self.captures)):
            raise ValueError("installed profile requires absolute explicit bindings")
        if len(self.inputs) != 3:
            raise ValueError("installed profile requires exactly three input files")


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
        paths.update(path.relative_to(REPO_ROOT).as_posix() for path in app_src.rglob("*.py") if "__pycache__" not in path.parts)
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


def _context(run_id: str, profile: InstalledCliProfile | None = None) -> str:
    document = {
        "format": "NN59-context-v1",
        "run_id": run_id,
        "source_revision": profile.source_revision if profile else "0" * 40,
        "source_files": _source_inventory(),
        "runtime": profile.runtime if profile else f"Python {sys.version_info.major}.{sys.version_info.minor}.{sys.version_info.micro}",
        "packages": _package_inventory(),
        "platform": f"{sys.platform}-{platform.machine()}",
    }
    encoded = json.dumps(document, separators=(",", ":"), ensure_ascii=True)
    if len(encoded.encode("utf-8")) > 4096:
        raise AssertionError("test context exceeds the NN59 context limit")
    return encoded


def _environment() -> dict[str, str]:
    env = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
    source_paths = (
        APP_ROOT / "src",
        REPO_ROOT / "code/packages/python/neural-graph-vm/src",
        REPO_ROOT / "code/packages/python/neural-network/src",
        REPO_ROOT / "code/packages/python/multi-directed-graph/src",
        REPO_ROOT / "code/packages/python/test-bootstrap/src",
    )
    prior = env.get("PYTHONPATH")
    env["PYTHONPATH"] = os.pathsep.join([*(str(path) for path in source_paths), *([prior] if prior else [])])
    return env


def _fraction_steps(steps: int) -> list[dict[str, object]]:
    """Expose the existing fixed rational oracle; never call the VM for truth.

    This is a teaching-task oracle for observed records, not a trainer API.
    Keeping the exact rational pre/post states makes a wrong loss, prediction or
    update independently visible even when a final classification still passes.
    """
    weight = Fraction(0)
    bias = Fraction(0)
    learning_rate = Fraction(1, 100)
    result = []
    for step in range(steps):
        x_raw, target_raw = STEP_ORDER[step % len(STEP_ORDER)]
        x, target = Fraction(x_raw), Fraction(target_raw)
        before = {"weight": weight, "bias": bias}
        prediction = weight * x + bias
        residual = prediction - target
        derivative = 2 * residual
        weight -= learning_rate * derivative * x
        bias -= learning_rate * derivative
        result.append(
            {"prediction": prediction, "loss": residual * residual, "before_parameters": before, "after_parameters": {"weight": weight, "bias": bias}}
        )
    return result


def _fraction_state(steps: int) -> tuple[Fraction, Fraction]:
    if steps == 0:
        return Fraction(0), Fraction(0)
    final = _fraction_steps(steps)[-1]["after_parameters"]
    return final["weight"], final["bias"]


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


def _confusion_counts(calls: list[dict[str, object]]) -> list[int]:
    counts = {"true_negative": 0, "false_positive": 0, "false_negative": 0, "true_positive": 0}
    for call in calls:
        target = float(call["target"])
        prediction = float(call["prediction"])
        if target == -1.0 and prediction < 0:
            counts["true_negative"] += 1
        elif target == -1.0:
            counts["false_positive"] += 1
        elif prediction < 0:
            counts["false_negative"] += 1
        else:
            counts["true_positive"] += 1
    return [counts[name] for name in ("true_negative", "false_positive", "false_negative", "true_positive")]


@unittest.skipUnless(HAS_POSIX_PINNED_FILESYSTEM, "POSIX pinned-directory CLI is unsupported on this host")
class PublicLifecycleCliTests(unittest.TestCase):
    execution_profile: InstalledCliProfile | None = None
    OWNED_CONTEXT_RUN_IDS = frozenset(
        {"full-run", "checkpoint-137", "prefix-137", "resumed-run"}
    )

    def bind_context_provider(
        self,
        provider: Callable[[str], object],
        expected_source_revision: str,
    ) -> None:
        """Bind one provider and revision to this owned case only."""
        if not callable(provider):
            raise TypeError("context provider must be callable")
        if type(expected_source_revision) is not str:
            raise TypeError("expected source revision must be text")
        self.context_provider = provider
        self.context_provider_revision = expected_source_revision

    def _provided_context(self, run_id: str) -> str:
        provider = self.context_provider
        expected_revision = self.context_provider_revision
        raw = provider(run_id)
        if type(raw) is not str:
            raise TypeError("context provider must return text")
        try:
            encoded = raw.encode("utf-8")
        except UnicodeEncodeError as error:
            raise ValueError("context provider returned invalid UTF-8 text") from error
        if len(encoded) > 4096:
            raise ValueError("context provider exceeded the 4096-byte limit")
        try:
            document = json.loads(raw)
            canonical = compact_bytes(document).decode("utf-8")
        except (json.JSONDecodeError, UnicodeDecodeError, TypeError, ValueError) as error:
            raise ValueError("context provider returned invalid JSON") from error
        expected_keys = (
            "format",
            "run_id",
            "source_revision",
            "source_files",
            "runtime",
            "packages",
            "platform",
        )
        if type(document) is not dict or tuple(document) != expected_keys or canonical != raw:
            raise ValueError("context provider returned a noncanonical context record")
        if document["format"] != "NN59-context-v1" or document["run_id"] != run_id:
            raise ValueError("context provider returned the wrong context identity")
        if type(document["source_revision"]) is not str or document["source_revision"] != expected_revision:
            raise ValueError("context provider returned the wrong source revision")
        return raw

    def _context(self, run_id: str) -> str:
        # Optional case-local hooks let the producer controller observe and
        # supply context at the owned request boundary. With neither hook set,
        # the public ordinary/installed behavior below is unchanged.
        observer = getattr(self, "context_identity_observer", None)
        if observer is not None:
            observer(run_id, _context)
        provider = getattr(self, "context_provider", None)
        if provider is not None and run_id in self.OWNED_CONTEXT_RUN_IDS:
            return self._provided_context(run_id)
        return _context(run_id) if self.execution_profile is None else _context(run_id, self.execution_profile)

    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory(prefix="nn59-cli-")
        self.addCleanup(self.temp.cleanup)
        self.root = trusted_temporary_root(self.temp.name)
        self.run_root = self.root / "runs"
        self.run_root.mkdir()
        self.physical_invocations: list[dict[str, object]] = []

    def tearDown(self) -> None:
        if self.execution_profile is not None:
            destination = self.execution_profile.captures / self._testMethodName
            shutil.copytree(self.root, destination)
            (destination / "physical-invocations.json").write_text(
                json.dumps(self.physical_invocations, indent=2, allow_nan=False), encoding="utf-8"
            )

    def _invoke(
        self,
        argv: list[str],
        *,
        instrumented: bool = False,
        mutate_first_target: bool = False,
        mutate_forward_weight: bool = False,
        mutate_first_update: bool = False,
    ) -> tuple[subprocess.CompletedProcess[str], list[dict[str, object]]]:
        profile = self.execution_profile
        env = _environment() if profile is None else {"PATH": "/usr/bin:/bin", "LC_ALL": "C.UTF-8"}
        if argv[0] in {"train", "resume"}:
            purpose = argv[0] + "-" + json.loads(argv[argv.index("--context-json") + 1])["run_id"]
        else:
            purpose = "infer-" + Path(argv[argv.index("--output-root") + 1]).name
        if profile is not None and argv[0] in {"train", "resume"}:
            argv = [*argv, *[token for flag, path in zip(
                ("--dataset-file", "--config-file", "--graph-file"), profile.inputs, strict=True
            ) for token in (flag, str(path))]]
        step_log = self.root / f"steps-{len(list(self.root.glob('steps-*.json')))}.json"
        env["NN59_TEST_STEP_LOG"] = str(step_log)
        forward_log = self.root / f"forwards-{len(list(self.root.glob('forwards-*.json')))}.json"
        compile_log = self.root / f"compiles-{len(list(self.root.glob('compiles-*.json')))}.json"
        env["NN59_TEST_FORWARD_LOG"] = str(forward_log)
        env["NN59_TEST_COMPILE_LOG"] = str(compile_log)
        origin_log = self.root / f"origins-{len(self.physical_invocations)}.json"
        if profile is not None:
            step_log = self.root / f"steps-{purpose}.json"
            forward_log = self.root / f"forwards-{purpose}.json"
            compile_log = self.root / f"compiles-{purpose}.json"
            origin_log = self.root / f"origins-{purpose}.json"
            env["NN59_TEST_STEP_LOG"] = str(step_log)
            env["NN59_TEST_FORWARD_LOG"] = str(forward_log)
            env["NN59_TEST_COMPILE_LOG"] = str(compile_log)
        env["NN59_TEST_ORIGIN_LOG"] = str(origin_log)
        if mutate_first_target:
            env["NN59_TEST_MUTATE_FIRST_TARGET"] = "1"
        if mutate_forward_weight:
            env["NN59_TEST_MUTATE_FORWARD_WEIGHT"] = "1"
        if mutate_first_update:
            env["NN59_TEST_MUTATE_FIRST_UPDATE"] = "1"
        prefix = [sys.executable] if profile is None else [str(profile.executable), "-B", "-I"]
        command = (
            [*prefix, str(TEST_ROOT / "instrumented_cli.py"), *argv] if instrumented else [*prefix, "-m", "scalar_affine_vm_experiment", *argv]
        )
        result = subprocess.run(
            command,
            cwd=REPO_ROOT if profile is None else profile.cwd,
            env=env,
            text=True,
            capture_output=True,
            check=False,
            timeout=60,
        )
        calls = json.loads(step_log.read_text(encoding="utf-8")) if step_log.exists() else []
        self.last_forwards = json.loads(forward_log.read_text(encoding="utf-8")) if forward_log.exists() else []
        self.last_compilations = json.loads(compile_log.read_text(encoding="utf-8")) if compile_log.exists() else []
        self.physical_invocations.append({
            "test_id": self.id(), "purpose": purpose, "argv": command, "cwd": str(REPO_ROOT if profile is None else profile.cwd), "env": env,
            "returncode": result.returncode, "stdout": result.stdout, "stderr": result.stderr,
            "steps": calls, "forwards": self.last_forwards, "compilations": self.last_compilations,
            "module_origins": json.loads(origin_log.read_text(encoding="utf-8")) if origin_log.exists() else [],
        })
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
            f"public CLI {action} failed (exit {result.returncode})\nstdout:\n{result.stdout}\nstderr:\n{result.stderr}",
        )

    def _train(self, run_id: str, *extra: str, instrumented: bool = False, mutant: bool = False, update_mutant: bool = False):
        args = [
            "train",
            "--run-root",
            str(self.run_root),
            "--context-json",
            self._context(run_id),
            *extra,
        ]
        return self._invoke(args, instrumented=instrumented, mutate_first_target=mutant, mutate_first_update=update_mutant)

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
        first_online = receipt["training_curve"][0]["pre_update_metrics"]
        self.assertAlmostEqual(first_online["mean_squared_error"], sum(call["loss"] for call in calls[:4]) / 4, delta=1e-12)
        self.assertEqual(
            [first_online[name] for name in ("true_negative", "false_positive", "false_negative", "true_positive")],
            [1, 1, 0, 2],
        )
        self.assertEqual(calls[0]["prediction"], 0.0)
        self.assertEqual(calls[0]["target"], -1.0)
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

        # Independently compare all six numeric fields per update: prediction,
        # loss and before/after weight+bias. Expected values come only from the
        # fixed Fraction recurrence, never VM/TrainingRun output.
        for index, (call, expected) in enumerate(zip(calls, _fraction_steps(400), strict=True)):
            with self.subTest(fraction_step=index):
                for field in ("prediction", "loss"):
                    self.assertAlmostEqual(call[field], float(expected[field]), delta=1e-12)
                for state_field in ("before_parameters", "after_parameters"):
                    for parameter in ("weight", "bias"):
                        self.assertAlmostEqual(call[state_field][parameter], float(expected[state_field][parameter]), delta=1e-12)

        checkpoint_result, _ = self._train("checkpoint-137", "--checkpoint-at", "137")
        self._require_success(checkpoint_result, "train --checkpoint-at 137")
        source_dir = self.run_root / "checkpoint-137"
        checkpoint = json.loads((source_dir / "resume-checkpoint.json").read_text(encoding="utf-8"))
        self.assertFalse((source_dir / "run_receipt.json").exists())
        self.assertEqual(checkpoint["next_step"], 137)
        self.assertEqual(len(checkpoint["completed_epoch_prefix"]), 34)
        self.assertEqual(checkpoint["partial_epoch_accumulator"]["sample_count"], 1)
        prefix_result, prefix_calls = self._train("prefix-137", "--checkpoint-at", "137", instrumented=True)
        self._require_success(prefix_result, "instrumented 137-step prefix")
        self.assertEqual(len(prefix_calls), 137)
        self.assertEqual(
            (self.run_root / "prefix-137" / "resume-checkpoint.json").read_bytes(),
            (source_dir / "resume-checkpoint.json").read_bytes(),
        )
        for epoch_index, epoch_record in enumerate(checkpoint["completed_epoch_prefix"]):
            observed = prefix_calls[epoch_index * 4 : epoch_index * 4 + 4]
            self.assertEqual(epoch_record["epoch"], epoch_index + 1)
            self.assertAlmostEqual(
                epoch_record["squared_error_sum"],
                sum(float(call["loss"]) for call in observed),
                delta=1e-12,
            )
            counts = _confusion_counts(observed)
            self.assertEqual(
                [epoch_record[name] for name in ("true_negative", "false_positive", "false_negative", "true_positive")],
                counts,
            )
        partial = checkpoint["partial_epoch_accumulator"]
        self.assertEqual(partial["epoch"], 35)
        self.assertAlmostEqual(partial["squared_error_sum"], float(prefix_calls[136]["loss"]), delta=1e-12)
        self.assertEqual(
            [partial[name] for name in ("true_negative", "false_positive", "false_negative", "true_positive")],
            _confusion_counts(prefix_calls[136:137]),
        )

        resumed_context = self._context("resumed-run")
        resume_result, resumed_calls = self._invoke(
            [
                "resume",
                "--run-root",
                str(self.run_root),
                "--source-run-id",
                "checkpoint-137",
                "--context-json",
                resumed_context,
            ],
            instrumented=True,
        )
        self._require_success(resume_result, "resume")
        resumed_dir = self.run_root / "resumed-run"
        resumed_receipt = json.loads((resumed_dir / "run_receipt.json").read_text(encoding="utf-8"))
        self.assertEqual(resumed_receipt["training_curve"], receipt["training_curve"])
        self.assertEqual(resumed_receipt["train_metrics"], receipt["train_metrics"])
        self.assertEqual((resumed_dir / "vm-state.json").read_bytes(), state_bytes)
        self.assertEqual(len(resumed_calls), 263)
        first_resumed = resumed_calls[0]
        second_resumed = resumed_calls[1]
        self.assertEqual(
            (first_resumed["sample_index"], first_resumed["x"], first_resumed["target"]),
            (137, -1.0, -1.0),
        )
        self.assertEqual(
            (first_resumed["before_next_sample_index"], first_resumed["after_next_sample_index"]),
            (137, 138),
        )
        self.assertEqual(
            (second_resumed["sample_index"], second_resumed["x"], second_resumed["target"]),
            (138, 1.0, 1.0),
        )
        uninterrupted_137 = calls[137]
        for field in ("prediction", "loss", "before_parameters", "after_parameters"):
            self.assertEqual(first_resumed[field], uninterrupted_137[field])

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
            ],
            instrumented=True,
        )
        self._require_success(infer_result, "infer")
        output = json.loads((inference_root / "inference-output.json").read_text(encoding="utf-8"))
        self.assertEqual(len(self.last_compilations), 1)
        projected = self.last_compilations[0]
        self.assertEqual((projected["magic"], projected["version"]), ("CANN", 0))
        self.assertIsNone(projected["model_id"])
        self.assertIsNone(projected["training_version"])
        self.assertEqual(
            projected["opcodes"],
            ["LOAD_CONST", "LOAD_INPUT", "LOAD_EDGE_WEIGHT", "MUL", "LOAD_EDGE_WEIGHT", "MUL", "ADD", "STORE_OUTPUT"],
        )
        self.assertEqual(
            [(edge["id"], edge["weight"]) for edge in projected["edges"]],
            [("00-weight", state["parameters"]["weight"]), ("01-bias", state["parameters"]["bias"]), ("02-output", 1.0)],
        )
        self.assertEqual(len(self.last_forwards), 2)
        self.assertEqual(
            [forward["outputs"]["y"] for forward in self.last_forwards],
            [result["score"] for result in json.loads((inference_root / "inference-output.json").read_text(encoding="utf-8"))["results"]],
        )
        for result, x in zip(output["results"], (-3, 3), strict=True):
            score = weight * x + bias
            self.assertAlmostEqual(result["score"], float(score), delta=1e-12)
            self.assertEqual(result["prediction"], 1 if score >= 0 else -1)

        mutant_root = self.root / "mutant-inference-results"
        mutant_result, _ = self._invoke(
            [
                "infer",
                "--bundle-root",
                str(full_dir),
                "--input-file",
                str(inference_input),
                "--output-root",
                str(mutant_root),
                "--expected-inventory-sha256",
                expected_inventory,
            ],
            instrumented=True,
            mutate_forward_weight=True,
        )
        self._require_success(mutant_result, "mutant forward inference")
        mutant_output = json.loads((mutant_root / "inference-output.json").read_text(encoding="utf-8"))
        expected_scores = [float(weight * x + bias) for x in (-3, 3)]
        mutant_scores = [result["score"] for result in mutant_output["results"]]
        self.assertNotEqual(mutant_scores, expected_scores)
        self.assertTrue(all(abs(actual - expected) > 1e-12 for actual, expected in zip(mutant_scores, expected_scores, strict=True)))
        self.assertTrue(
            all(
                any(edge["id"] == "00-weight" and edge["weight"] == state["parameters"]["weight"] + 0.5 for edge in forward["edges"])
                for forward in self.last_forwards
            )
        )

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
        mutant_state = json.loads((self.run_root / "mutant-run" / "vm-state.json").read_text(encoding="utf-8"))
        expected_weight, expected_bias = _fraction_state(400)
        self.assertNotAlmostEqual(mutant_state["parameters"]["weight"], float(expected_weight), delta=1e-12)
        self.assertNotAlmostEqual(mutant_state["parameters"]["bias"], float(expected_bias), delta=1e-12)

    def test_wrong_vm_update_mutant_fails_independent_fraction_state_oracle(self) -> None:
        result, calls = self._train("wrong-update", instrumented=True, update_mutant=True)
        self._require_success(result, "wrong-update mutant train")
        self.assertEqual(len(calls), 400)
        self.assertAlmostEqual(calls[0]["after_parameters"]["weight"] - float(_fraction_state(1)[0]), 0.125, delta=1e-15)
        actual = json.loads((self.run_root / "wrong-update" / "vm-state.json").read_bytes())
        expected_weight, expected_bias = _fraction_state(400)
        self.assertGreater(abs(actual["parameters"]["weight"] - float(expected_weight)), 1e-10)
        self.assertGreater(abs(actual["parameters"]["bias"] - float(expected_bias)), 1e-10)


if __name__ == "__main__":
    unittest.main()
