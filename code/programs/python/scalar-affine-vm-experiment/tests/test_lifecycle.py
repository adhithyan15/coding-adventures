"""Deterministic unit and bounded negative tests for NN59 pure lifecycle logic."""

from __future__ import annotations

import ast
import hashlib
import json
import os
import random
import runpy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from fixture_path_support import trusted_temporary_root

from scalar_affine_vm_experiment import cli
from scalar_affine_vm_experiment.cli import _atomic_create_at, _open_directory, _stage_name, _write_run
from scalar_affine_vm_experiment.lifecycle import (
    ALL_ROWS,
    TRAIN_ROWS,
    ContractError,
    RunInputs,
    TrainingRun,
    _load_config,
    _load_dataset,
    _load_graph,
    _metrics,
    _scheduled_row,
    _scores,
    compact_bytes,
    expected_dataset_bytes,
    infer,
    parse_json_bytes,
)


def _has_posix_pinned_filesystem() -> bool:
    required = (os.open, os.stat, os.link, os.unlink, os.mkdir)
    return (
        os.name == "posix"
        and hasattr(os, "O_DIRECTORY")
        and hasattr(os, "O_NOFOLLOW")
        and hasattr(os, "supports_dir_fd")
        and all(operation in os.supports_dir_fd for operation in required)
    )

APP_ROOT = Path(__file__).resolve().parents[1]
REPO_ROOT = Path(__file__).resolve().parents[5]
DATASET_PATH = REPO_ROOT / "code/datasets/scalar-threshold-v1/rows.jsonl"
GRAPH_PATH = APP_ROOT / "graph.json"
CONFIG_PATH = APP_ROOT / "run-config.json"


def _context(run_id: str = "unit-run") -> bytes:
    paths = (
        "code/packages/python/neural-network/src/neural_network/__init__.py",
        "code/packages/python/multi-directed-graph/src/multi_directed_graph/__init__.py",
        "code/packages/python/multi-directed-graph/src/multi_directed_graph/multi_directed_graph.py",
        *("code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/" + name for name in ("__init__.py", "cli.py", "lifecycle.py")),
        "code/datasets/scalar-threshold-v1/generate.py",
        "code/packages/python/neural-graph-vm/src/neural_graph_vm/__init__.py",
        "code/programs/python/scalar-affine-vm-experiment/src/scalar_affine_vm_experiment/__main__.py",
    )
    document = {
        "format": "NN59-context-v1",
        "run_id": run_id,
        "source_revision": "0" * 40,
        "source_files": [{"path": path, "sha256": "0" * 64} for path in sorted(paths)],
        "runtime": "Python 3.12.14",
        "packages": [{"name": "fixture", "version": "1"}],
        "platform": "test",
    }
    return compact_bytes(document)


def _inputs(run_id: str = "unit-run") -> RunInputs:
    return RunInputs(DATASET_PATH.read_bytes(), CONFIG_PATH.read_bytes(), GRAPH_PATH.read_bytes(), _context(run_id))


def _publication_files() -> dict[str, bytes]:
    """Opaque bytes for adapter-only fault tests, never public model artifacts."""
    names = (
        "dataset.jsonl",
        "run-config.json",
        "graph.json",
        "resume-checkpoint.json",
        "instruction-trace.json",
        "vm-state.json",
        "inventory.json",
        "inference-input.json",
        "inference-output.json",
    )
    return {**dict.fromkeys(names, b"bounded"), "run_receipt.json": b"complete"}


class ParserBoundaryTests(unittest.TestCase):
    def test_duplicate_unknown_nonfinite_depth_and_string_limits_reject(self) -> None:
        for raw in (
            b'{"a":1,"a":2}',
            b'{"a":NaN}',
            b'{"a":Infinity}',
            b'{"a":0,"b":{"c":{"d":{"e":{"f":{"g":1}}}}}}',
            b'{"a":"' + b"x" * 129 + b'"}',
            b"\xff",
        ):
            with self.subTest(raw=raw[:24]), self.assertRaises(ContractError):
                parse_json_bytes(raw)

    def test_oversized_input_rejected_before_json_parse(self) -> None:
        with self.assertRaisesRegex(ContractError, "oversized"):
            parse_json_bytes(b" " * 4097)
        with self.assertRaisesRegex(ContractError, "numeric token"):
            parse_json_bytes(b"1" * 25)
        with self.assertRaisesRegex(ContractError, "numeric token"):
            parse_json_bytes(b"1" * 4096, 4096)
        with self.assertRaisesRegex(ContractError, "object exceeds"):
            parse_json_bytes(b"{" + b",".join(f'"k{i}":0'.encode() for i in range(33)) + b"}")

    def test_dataset_regeneration_and_exact_schema(self) -> None:
        raw = DATASET_PATH.read_bytes()
        generated = runpy.run_path(str(REPO_ROOT / "code/datasets/scalar-threshold-v1/generate.py"))["dataset_bytes"]()
        self.assertEqual(generated, raw)
        self.assertEqual(raw, expected_dataset_bytes())
        rows = _load_dataset(raw)
        self.assertEqual(len(rows), 8)
        self.assertEqual([(row["id"], row["partition"], row["x"], row["target"]) for row in rows], list(ALL_ROWS))
        with self.assertRaises(ContractError):
            _load_dataset(raw.replace(b'"target":-1', b'"target":1', 1))
        with self.assertRaises(ContractError):
            _load_dataset(raw + b" " * (4097 - len(raw)))

    def test_config_and_graph_admission_are_closed(self) -> None:
        dataset = DATASET_PATH.read_bytes()
        graph = GRAPH_PATH.read_bytes()
        config = CONFIG_PATH.read_bytes()
        _load_config(config, dataset, graph)
        _load_graph(graph)
        altered = json.loads(config)
        altered["epochs"] = True
        with self.assertRaises(ContractError):
            _load_config(compact_bytes(altered), dataset, graph)
        altered = json.loads(config)
        altered["dataset_sha256"] = "0" * 64
        with self.assertRaises(ContractError):
            _load_config(compact_bytes(altered), dataset, graph)
        graph_doc = json.loads(graph)
        graph_doc["edges"][1]["annotations"]["nn.param"] = "weight"
        with self.assertRaises(ContractError):
            _load_graph(compact_bytes(graph_doc))


class CheckpointAndInferenceTests(unittest.TestCase):
    def test_resume_checkpoint_rejects_tampering_and_preserves_cursor(self) -> None:
        run = TrainingRun(_inputs())
        files = run.run(stop_at=137)
        checkpoint = json.loads(files["resume-checkpoint.json"])
        self.assertEqual(checkpoint["next_step"], 137)
        resumed = TrainingRun(_inputs("resumed"), files["resume-checkpoint.json"])
        self.assertEqual(resumed.state.next_sample_index, 137)
        self.assertEqual(len(resumed.prefix), 34)
        self.assertEqual(resumed.partial["sample_count"], 1)

        changed = dict(checkpoint)
        changed["next_step"] = 138
        with self.assertRaises(ContractError):
            TrainingRun(_inputs("tampered"), compact_bytes(changed))
        changed = dict(checkpoint)
        changed["state_sha256"] = "0" * 64
        with self.assertRaises(ContractError):
            TrainingRun(_inputs("tampered"), compact_bytes(changed))
        with self.assertRaises(ContractError):
            TrainingRun(_inputs("tampered"), b" " * 32769)
        with self.assertRaises(ContractError):
            TrainingRun(_inputs("tampered"), b'{"format":"NN59-checkpoint-v1","format":"NN59-checkpoint-v1"}')

    def test_inference_is_vm_driven_and_rejects_bad_bundle_inputs(self) -> None:
        run = TrainingRun(_inputs())
        files = run.run()
        bundle = {name: files[name] for name in ("graph.json", "vm-state.json", "inventory.json")}
        inventory_sha = hashlib.sha256(bundle["inventory.json"]).hexdigest()
        request = compact_bytes({"format": "NN59-inference-input-v1", "rows": [{"id": "left", "x": -3}, {"id": "right", "x": 3}]})
        output = json.loads(infer(bundle, request, inventory_sha))
        self.assertEqual([item["id"] for item in output["results"]], ["left", "right"])
        self.assertLess(output["results"][0]["score"], 0.0)
        self.assertGreater(output["results"][1]["score"], 0.0)
        with self.assertRaises(ContractError):
            infer(bundle, request, "0" * 64)
        with self.assertRaises(ContractError):
            infer(bundle, compact_bytes({"format": "NN59-inference-input-v1", "rows": [{"id": "same", "x": 1}, {"id": "same", "x": -1}]}), inventory_sha)
        with self.assertRaises(ContractError):
            infer(bundle, compact_bytes({"format": "NN59-inference-input-v1", "rows": [{"id": "zero", "x": 0}]}), inventory_sha)
        nine_rows = [{"id": f"row-{index}", "x": 1 if index % 2 else -1} for index in range(9)]
        with self.assertRaises(ContractError):
            infer(bundle, compact_bytes({"format": "NN59-inference-input-v1", "rows": nine_rows}), inventory_sha)
        over = dict(bundle)
        over["graph.json"] = b" " * 4097
        with self.assertRaises(ContractError):
            infer(over, request, inventory_sha)

    def test_property_seeded_cursor_rows_and_identities(self) -> None:
        rng = random.Random(590021)
        train = tuple((row[0], row[2], row[3]) for row in ALL_ROWS[:4])
        for _ in range(1000):
            cursor = rng.randrange(400)
            self.assertEqual(_scheduled_row(train, cursor), train[cursor % 4])
            self.assertEqual((cursor // 4, cursor % 4), divmod(cursor, 4))
        for invalid in (-1, 400, True, 1.0):
            with self.assertRaises(ContractError):
                _scheduled_row(train, invalid)

    def test_epoch_one_frozen_state_is_separate_from_online_curve(self) -> None:
        run = TrainingRun(_inputs())
        run.run(stop_at=4)
        score_list = _scores(run.module, run.state, list(TRAIN_ROWS))
        metrics = _metrics(list(TRAIN_ROWS), score_list)
        self.assertEqual(metrics["accuracy"], 1.0)
        self.assertEqual(run.state.next_sample_index, 4)

    @unittest.skipUnless(_has_posix_pinned_filesystem(), "POSIX pinned-directory publisher is unsupported on this host")
    def test_write_failure_leaves_no_receipt_and_never_overwrites(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            root = trusted_temporary_root(directory)
            files = _publication_files()
            with (
                patch("scalar_affine_vm_experiment.cli._atomic_create_at", side_effect=OSError("full")),
                self.assertRaises(OSError),
            ):
                _write_run(root, "failed-run", files)
            run_dir = root / "failed-run"
            self.assertTrue((run_dir / "dataset.jsonl").exists())
            self.assertFalse((run_dir / "run_receipt.json").exists())
            with self.assertRaises(FileExistsError):
                _write_run(root, "failed-run", files)

    def test_pure_lifecycle_has_no_ambient_io_or_random_imports(self) -> None:
        source = (APP_ROOT / "src/scalar_affine_vm_experiment/lifecycle.py").read_text(encoding="utf-8")
        tree = ast.parse(source)
        banned = {"os", "pathlib", "subprocess", "socket", "time", "random", "secrets"}
        imported = {alias.name.split(".")[0] for node in ast.walk(tree) if isinstance(node, ast.Import) for alias in node.names}
        imported.update(node.module.split(".")[0] for node in ast.walk(tree) if isinstance(node, ast.ImportFrom) and node.module)
        self.assertFalse(imported & banned, imported & banned)


@unittest.skipUnless(_has_posix_pinned_filesystem(), "POSIX pinned-directory publisher is unsupported on this host")
class PublisherAtomicityTests(unittest.TestCase):
    def _publish(self, directory_fd: int, payload: bytes) -> str | None:
        return _atomic_create_at(directory_fd, "run_receipt.json", payload)

    def test_deterministic_exclusive_stage_handles_short_writes(self) -> None:
        payload = b"complete receipt bytes"
        with tempfile.TemporaryDirectory() as directory:
            root = trusted_temporary_root(directory)
            directory_fd = _open_directory(root)
            actual_write = os.write

            def short_write(fd: int, data: bytes) -> int:
                return actual_write(fd, data[: max(1, len(data) // 3)])

            try:
                with patch("scalar_affine_vm_experiment.cli.os.write", side_effect=short_write):
                    self.assertIsNone(self._publish(directory_fd, payload))
            finally:
                os.close(directory_fd)
            self.assertEqual((root / "run_receipt.json").read_bytes(), payload)
            self.assertFalse((root / _stage_name(payload)).exists())

    def test_stage_collision_is_foreign_and_never_removed_or_overwritten(self) -> None:
        payload = b"receipt"
        with tempfile.TemporaryDirectory() as directory:
            root = trusted_temporary_root(directory)
            stage = root / _stage_name(payload)
            stage.write_bytes(b"foreign")
            directory_fd = _open_directory(root)
            try:
                with self.assertRaises(FileExistsError):
                    self._publish(directory_fd, payload)
            finally:
                os.close(directory_fd)
            self.assertEqual(stage.read_bytes(), b"foreign")
            self.assertFalse((root / "run_receipt.json").exists())

    def test_precommit_link_failure_cleans_owned_stage_and_publishes_nothing(self) -> None:
        payload = b"precommit link fault"
        with tempfile.TemporaryDirectory() as directory:
            root = trusted_temporary_root(directory)
            directory_fd = _open_directory(root)
            try:
                with patch("scalar_affine_vm_experiment.cli.os.link", side_effect=OSError("unsupported")), self.assertRaisesRegex(OSError, "unsupported"):
                    self._publish(directory_fd, payload)
            finally:
                os.close(directory_fd)
            self.assertFalse((root / "run_receipt.json").exists())
            self.assertFalse((root / _stage_name(payload)).exists())

    def test_no_progress_write_fails_before_commit_and_cleans_stage(self) -> None:
        payload = b"short write fault"
        with tempfile.TemporaryDirectory() as directory:
            root = trusted_temporary_root(directory)
            directory_fd = _open_directory(root)
            try:
                with patch("scalar_affine_vm_experiment.cli.os.write", return_value=0), self.assertRaisesRegex(OSError, "no progress"):
                    self._publish(directory_fd, payload)
            finally:
                os.close(directory_fd)
            self.assertFalse((root / "run_receipt.json").exists())
            self.assertFalse((root / _stage_name(payload)).exists())

    def test_stage_readback_fault_retains_no_success_record(self) -> None:
        payload = b"readback fault"
        with tempfile.TemporaryDirectory() as directory:
            root = trusted_temporary_root(directory)
            directory_fd = _open_directory(root)
            actual_read = cli._read_at

            def tampered_read(fd: int, name: str, limit: int) -> bytes:
                if name == _stage_name(payload):
                    return b"tampered"
                return actual_read(fd, name, limit)

            try:
                with patch("scalar_affine_vm_experiment.cli._read_at", side_effect=tampered_read), self.assertRaisesRegex(ContractError, "readback"):
                    self._publish(directory_fd, payload)
            finally:
                os.close(directory_fd)
            self.assertFalse((root / "run_receipt.json").exists())
            self.assertFalse((root / _stage_name(payload)).exists())

    def test_postcommit_cleanup_fault_returns_committed_diagnostic_without_unlinking_target(self) -> None:
        payload = b"committed despite private alias cleanup fault"
        with tempfile.TemporaryDirectory() as directory:
            root = trusted_temporary_root(directory)
            directory_fd = _open_directory(root)
            try:
                with patch("scalar_affine_vm_experiment.cli.os.unlink", side_effect=OSError("cleanup denied")) as unlink:
                    diagnostic = self._publish(directory_fd, payload)
            finally:
                os.close(directory_fd)
            self.assertIn("cleanup deferred", diagnostic or "")
            target = root / "run_receipt.json"
            stage = root / _stage_name(payload)
            self.assertEqual(target.read_bytes(), payload)
            self.assertTrue(stage.exists())
            self.assertEqual(target.stat().st_ino, stage.stat().st_ino)
            self.assertEqual([call.args[0] for call in unlink.call_args_list], [_stage_name(payload)])

    def test_foreign_replacement_is_retained_and_never_unlinked(self) -> None:
        payload = b"ownership check"
        with tempfile.TemporaryDirectory() as directory:
            root = trusted_temporary_root(directory)
            directory_fd = _open_directory(root)
            actual_read = cli._read_at
            stage = _stage_name(payload)

            def replace_stage(fd: int, name: str, limit: int) -> bytes:
                if name == stage:
                    os.rename(stage, stage + ".retained", src_dir_fd=fd, dst_dir_fd=fd)
                    foreign_fd = os.open(stage, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600, dir_fd=fd)
                    os.write(foreign_fd, b"foreign replacement")
                    os.close(foreign_fd)
                    return b"foreign replacement"
                return actual_read(fd, name, limit)

            try:
                with (
                    patch("scalar_affine_vm_experiment.cli._read_at", side_effect=replace_stage),
                    self.assertRaisesRegex(ContractError, "ownership is uncertain"),
                ):
                    self._publish(directory_fd, payload)
            finally:
                os.close(directory_fd)
            self.assertFalse((root / "run_receipt.json").exists())
            self.assertEqual((root / stage).read_bytes(), b"foreign replacement")

    def test_existing_publication_target_is_never_overwritten(self) -> None:
        payload = b"new receipt"
        with tempfile.TemporaryDirectory() as directory:
            root = trusted_temporary_root(directory)
            target = root / "run_receipt.json"
            target.write_bytes(b"original")
            directory_fd = _open_directory(root)
            try:
                with self.assertRaises(FileExistsError):
                    self._publish(directory_fd, payload)
            finally:
                os.close(directory_fd)
            self.assertEqual(target.read_bytes(), b"original")
            self.assertFalse((root / _stage_name(payload)).exists())


if __name__ == "__main__":
    unittest.main()
