#!/usr/bin/env python3
"""Finite tests for the BLE waiter-control graph and result gate."""

from __future__ import annotations

import importlib
import json
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Any
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

gate = importlib.import_module("board_vm_bluetooth_write_controls")

from board_vm_bluetooth_write_controls import (
    _MUTANT_NEW,
    _MUTANT_OLD,
    FAIL_MARKER,
    MUTANT_REL,
    PACKAGE,
    PASS_MARKER,
    TEST_TARGET,
    _artifact_path,
    _control_outcome,
    _copy_closure,
    _refresh_copy_manifest,
    _selected_graph,
    _verify_copy_pair,
)


class CommandReceiptTests(unittest.TestCase):
    def test_failed_command_is_durably_recorded_before_error(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            receipt_root = Path(temp)
            with (
                mock.patch.object(gate, "_ACTIVE_RECEIPT_DIR", receipt_root),
                mock.patch.object(gate, "_COMMAND_SEQUENCE", 0),
                mock.patch.object(gate, "_run", return_value=(17, "raw stdout", "raw stderr", None, False)),
                self.assertRaises(RuntimeError),
            ):
                gate._checked_run(["cargo", "test"], Path(temp), 1)
            receipt = json.loads((receipt_root / "commands/001-cargo.json").read_text())
            self.assertEqual(receipt["returncode"], 17)
            self.assertEqual(receipt["stdout"], "raw stdout")
            self.assertEqual(receipt["stderr"], "raw stderr")

    def test_failed_named_metadata_command_keeps_its_phase_label(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            receipt_root = Path(temp)
            with (
                mock.patch.object(gate, "_ACTIVE_RECEIPT_DIR", receipt_root),
                mock.patch.object(gate, "_COMMAND_SEQUENCE", 0),
                mock.patch.object(gate, "_run", return_value=(101, "", "offline cache miss", None, False)),
                self.assertRaises(RuntimeError),
            ):
                gate._checked_run(
                    ["cargo", "metadata", "--offline"],
                    Path(temp),
                    gate.TIMEOUT_SECONDS,
                    label="metadata-offline",
                )
            receipt = json.loads(
                (receipt_root / "commands/001-metadata-offline.json").read_text()
            )
            self.assertEqual(receipt["label"], "metadata-offline")
            self.assertEqual(receipt["returncode"], 101)


class CargoCachePrimeTests(unittest.TestCase):
    def _repo_with_lock(self, root: Path) -> tuple[Path, Path]:
        rust_root = root / "code/packages/rust"
        rust_root.mkdir(parents=True)
        (rust_root / "Cargo.lock").write_bytes(b"version = 4\n")
        (rust_root / "Cargo.toml").write_text("[workspace]\n", encoding="utf-8")
        return root, rust_root

    @staticmethod
    def _cargo_result(stdout: str = "{}") -> tuple[str, dict[str, Any]]:
        return stdout, {"stdout": stdout, "stderr": "", "returncode": 0}

    def test_prime_then_offline_recheck_use_the_same_locked_host_query(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            repo, rust_root = self._repo_with_lock(Path(temp))
            checked_run = mock.Mock(side_effect=[self._cargo_result(), self._cargo_result()])
            graph = {"target_triple": "aarch64-apple-darwin", "packages": []}
            with (
                mock.patch.object(gate, "_checked_run", checked_run),
                mock.patch.object(gate, "_selected_graph", return_value=graph) as selected_graph,
            ):
                offline, actual_graph, warm_receipt, offline_receipt = (
                    gate._verified_cargo_metadata(
                        repo, rust_root, "aarch64-apple-darwin", b"pinned lock bytes"
                    )
                )

            base = [
                "cargo", "metadata", "--format-version", "1",
                "--manifest-path", str(rust_root / "Cargo.toml"), "--locked",
            ]
            suffix = [
                "--filter-platform", "aarch64-apple-darwin",
                "--features", f"{PACKAGE}/{gate.FEATURE}",
            ]
            self.assertEqual(
                checked_run.call_args_list,
                [
                    mock.call(
                        base + suffix, repo, gate.TIMEOUT_SECONDS, label="metadata-warm"
                    ),
                    mock.call(
                        base + ["--offline"] + suffix,
                        repo,
                        gate.TIMEOUT_SECONDS,
                        label="metadata-offline",
                    ),
                ],
            )
            self.assertEqual(selected_graph.call_count, 2)
            self.assertEqual(offline, {})
            self.assertEqual(actual_graph, graph)
            self.assertEqual(warm_receipt["selected_graph_sha256"], gate._sha256(gate._json_bytes(graph)))
            self.assertIn("stdout_sha256", warm_receipt)
            self.assertIn("stdout_sha256", offline_receipt)

    def test_copy_metadata_queries_keep_generic_receipts(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            repo, rust_root = self._repo_with_lock(Path(temp))
            checked_run = mock.Mock(side_effect=[self._cargo_result(), self._cargo_result()])
            with mock.patch.object(gate, "_checked_run", checked_run):
                gate._cargo_metadata(
                    repo, rust_root, "aarch64-apple-darwin", locked=False, offline=False
                )
                gate._cargo_metadata(
                    repo, rust_root, "aarch64-apple-darwin", locked=True, offline=True
                )
            self.assertEqual(len(checked_run.call_args_list), 2)
            self.assertNotIn("label", checked_run.call_args_list[0].kwargs)
            self.assertNotIn("label", checked_run.call_args_list[1].kwargs)
            self.assertNotIn("--offline", checked_run.call_args_list[0].args[0])
            self.assertIn("--offline", checked_run.call_args_list[1].args[0])

    def test_prime_or_offline_probe_failure_stops_before_source_copy(self) -> None:
        cases = (
            ("warm", [RuntimeError("warm failed")], 1, 0),
            (
                "offline",
                [self._cargo_result(), RuntimeError("offline failed")],
                2,
                1,
            ),
        )
        for name, outcomes, expected_commands, expected_graphs in cases:
            with self.subTest(name=name), tempfile.TemporaryDirectory() as temp:
                repo, _rust_root = self._repo_with_lock(Path(temp))
                checked_run = mock.Mock(side_effect=outcomes)
                with (
                    mock.patch.object(gate, "_host_triple", return_value=("aarch64-apple-darwin", {})),
                    mock.patch.object(gate, "_hash_file", return_value="a" * 64),
                    mock.patch.object(gate, "_candidate_status", return_value=("", "b" * 64)),
                    mock.patch.object(gate, "_checked_run", checked_run),
                    mock.patch.object(gate, "_selected_graph", return_value={}) as selected_graph,
                    mock.patch.object(gate, "_copy_closure") as copy_closure,
                    mock.patch.object(gate, "_run_copy") as run_copy,
                    self.assertRaisesRegex(RuntimeError, f"{name} failed"),
                ):
                    gate._run_gate(repo, Path(temp) / "receipts", Path(temp) / "scratch")
                self.assertEqual(checked_run.call_count, expected_commands)
                self.assertEqual(selected_graph.call_count, expected_graphs)
                copy_closure.assert_not_called()
                run_copy.assert_not_called()

    def test_graph_change_between_prime_and_offline_probe_fails_before_copy(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            repo, rust_root = self._repo_with_lock(Path(temp))
            checked_run = mock.Mock(side_effect=[self._cargo_result(), self._cargo_result()])
            trace = mock.Mock()
            hash_file = mock.Mock(return_value="a" * 64)
            trace.attach_mock(hash_file, "hash_file")
            trace.attach_mock(checked_run, "cargo_metadata")
            with (
                mock.patch.object(gate, "_host_triple", return_value=("aarch64-apple-darwin", {})),
                mock.patch.object(gate, "_hash_file", hash_file),
                mock.patch.object(gate, "_candidate_status", return_value=("", "b" * 64)),
                mock.patch.object(gate, "_checked_run", checked_run),
                mock.patch.object(
                    gate, "_selected_graph", side_effect=[{"packages": ["warm"]}, {"packages": ["offline"]}]
                ),
                mock.patch.object(gate, "_copy_closure") as copy_closure,
                mock.patch.object(gate, "_run_copy") as run_copy,
                self.assertRaisesRegex(RuntimeError, "graph differs from the locked host cache prime"),
            ):
                gate._run_gate(repo, Path(temp) / "receipts", Path(temp) / "scratch")
            self.assertEqual(checked_run.call_count, 2)
            calls = trace.mock_calls
            first_metadata = next(index for index, call in enumerate(calls) if call[0] == "cargo_metadata")
            hashes_before = calls[:first_metadata]
            self.assertTrue(hashes_before)
            self.assertTrue(all(call[0] == "hash_file" for call in hashes_before))
            hashed_paths = {call.args[0] for call in hashes_before}
            self.assertIn(rust_root / "Cargo.toml", hashed_paths)
            self.assertIn(rust_root / "Cargo.lock", hashed_paths)
            copy_closure.assert_not_called()
            run_copy.assert_not_called()


class DeadlineControlTests(unittest.TestCase):
    def test_mutant_failure_keeps_distinct_baseline_receipt(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            source = root / "baseline/source"
            source.mkdir(parents=True)
            mutant_source = root / "mutant/source"
            mutant_source.mkdir(parents=True)
            executable = root / "macos_no_radio"
            executable.write_bytes(b"synthetic stable executable")
            outcomes = [
                (0, PASS_MARKER + "\n", "", None, False),
                (1, "unrelated failure\n", "", None, False),
            ]
            with (
                mock.patch.object(gate, "_ACTIVE_RECEIPT_DIR", root),
                mock.patch.object(gate, "_run", side_effect=outcomes),
            ):
                baseline = gate._run_control(executable, source, "baseline", False)
                with self.assertRaises(RuntimeError):
                    gate._run_control(executable, mutant_source, "mutant", True)
            baseline_receipt = json.loads((root / "control-baseline.json").read_text())
            mutant_receipt = json.loads((root / "control-mutant.json").read_text())
            self.assertEqual(baseline["run_label"], "baseline")
            self.assertEqual(baseline_receipt["status"], "completed")
            self.assertEqual(baseline_receipt["stdout"], PASS_MARKER + "\n")
            self.assertEqual(mutant_receipt["status"], "rejected")
            self.assertEqual(mutant_receipt["run_label"], "mutant")

    def test_only_named_exit_one_is_accepted_for_mutant(self) -> None:
        self.assertTrue(_control_outcome(1, FAIL_MARKER + "\n", None, False, True))
        for args in (
            (101, FAIL_MARKER, None, False, True),
            (1, FAIL_MARKER, None, True, True),
            (-9, FAIL_MARKER, None, False, True),
            (1, FAIL_MARKER + "\n" + PASS_MARKER, None, False, True),
            (1, FAIL_MARKER + " trailing text", None, False, True),
            (1, "prefix " + FAIL_MARKER, None, False, True),
            (1, FAIL_MARKER + "\nBVMS58_DEADLINE_EXIT_CONTROL=FAIL other", None, False, True),
            (1, FAIL_MARKER + "\nprefix " + PASS_MARKER, None, False, True),
            (1, "unrelated assertion failed", None, False, True),
            (1, FAIL_MARKER, "launch failed", False, True),
        ):
            with self.subTest(args=args):
                self.assertFalse(_control_outcome(*args))

    def test_baseline_requires_one_pass_marker_and_zero_exit(self) -> None:
        self.assertTrue(_control_outcome(0, PASS_MARKER + "\n", None, False, False))
        self.assertFalse(_control_outcome(0, PASS_MARKER + "\n" + PASS_MARKER, None, False, False))
        self.assertFalse(_control_outcome(1, PASS_MARKER, None, False, False))
        self.assertFalse(_control_outcome(0, FAIL_MARKER, None, False, False))

    def test_source_anchor_is_unique_and_mutation_is_one_exact_change(self) -> None:
        source = (
            "fn write() {\n"
            + _MUTANT_OLD
            + "\n}\n"
        )
        self.assertEqual(source.count(_MUTANT_OLD), 1)
        mutated = source.replace(_MUTANT_OLD, _MUTANT_NEW, 1)
        self.assertEqual(mutated.count(_MUTANT_OLD), 0)
        self.assertEqual(mutated.count(_MUTANT_NEW), 1)
        self.assertEqual(MUTANT_REL.as_posix(), "code/packages/rust/board-vm-bluetooth/src/macos_core_bluetooth.rs")

    def test_owned_copies_allow_only_the_named_source_mutation(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp) / "checkout"
            rust_root = root / "code/packages/rust"
            package_root = rust_root / PACKAGE
            source_file = root / MUTANT_REL
            source_file.parent.mkdir(parents=True)
            package_root.mkdir(parents=True, exist_ok=True)
            (package_root / "Cargo.toml").write_text(
                '[package]\nname = "board-vm-bluetooth"\nversion = "0.1.0"\n',
                encoding="utf-8",
            )
            source_file.write_text("before\n" + _MUTANT_OLD + "\nafter\n", encoding="utf-8")
            baseline = _copy_closure(
                root, Path(temp) / "baseline", [package_root], rust_root, b"lock\n", False
            )
            mutant = _copy_closure(
                root, Path(temp) / "mutant", [package_root], rust_root, b"lock\n", True
            )
            _refresh_copy_manifest(baseline)
            _refresh_copy_manifest(mutant)
            _verify_copy_pair({"copy": baseline}, {"copy": mutant})

            copied_manifest = Path(mutant["source_root"]) / "code/packages/rust/board-vm-bluetooth/Cargo.toml"
            copied_manifest.write_text(
                copied_manifest.read_text(encoding="utf-8") + "# drift\n", encoding="utf-8"
            )
            _refresh_copy_manifest(mutant)
            with self.assertRaises(RuntimeError):
                _verify_copy_pair({"copy": baseline}, {"copy": mutant})

    def test_selected_graph_includes_root_dev_but_not_dependency_dev_edges(self) -> None:
        root_manifest = "/repo/code/packages/rust/board-vm-bluetooth/Cargo.toml"
        dep_manifest = "/repo/code/packages/rust/board-vm-client/Cargo.toml"
        dev_manifest = "/repo/code/packages/rust/not-in-closure/Cargo.toml"
        transitive_dev_manifest = "/repo/code/packages/rust/transitive-test-only/Cargo.toml"
        root_id = f"path+file:///repo/code/packages/rust/board-vm-bluetooth#{PACKAGE}@0.1.0"
        dep_id = "path+file:///repo/code/packages/rust/board-vm-client#board-vm-client@0.1.0"
        dev_id = "path+file:///repo/code/packages/rust/not-in-closure#not-in-closure@0.1.0"
        transitive_dev_id = "path+file:///repo/code/packages/rust/transitive-test-only#transitive-test-only@0.1.0"
        registry_id = "registry+https://github.com/rust-lang/crates.io-index#serde@1.0.0"

        def package(package_id: str, name: str, manifest: str, target: str, kind: str) -> dict:
            return {
                "id": package_id,
                "name": name,
                "version": "0.1.0",
                "source": None,
                "checksum": None,
                "manifest_path": manifest,
                "targets": [{
                    "name": target,
                    "kind": [kind],
                    "crate_types": ["bin" if kind == "test" else "lib"],
                    "src_path": manifest.rsplit("/", 1)[0] + ("/tests/macos_no_radio.rs" if kind == "test" else "/src/lib.rs"),
                    "test": kind == "test",
                    "doctest": False,
                    "doc": False,
                    "edition": "2021",
                }],
            }

        metadata = {
            "workspace_root": "/repo/code/packages/rust",
            "packages": [
                package(root_id, PACKAGE, root_manifest, TEST_TARGET, "test"),
                package(dep_id, "board-vm-client", dep_manifest, "board_vm_client", "lib"),
                package(dev_id, "not-in-closure", dev_manifest, "not_in_closure", "lib"),
                package(transitive_dev_id, "transitive-test-only", transitive_dev_manifest, "transitive_test_only", "lib"),
                dict(package(registry_id, "serde", "/registry/serde/Cargo.toml", "serde", "lib"),
                     version="1.0.0", source="registry+https://github.com/rust-lang/crates.io-index", checksum=None),
            ],
            "resolve": {"nodes": [
                {
                    "id": root_id,
                    "features": ["macos-no-radio-tests"],
                    "deps": [
                        {"pkg": dep_id, "name": "board-vm-client", "dep_kinds": [{"kind": None, "target": None}]},
                        {"pkg": dev_id, "name": "not-in-closure", "dep_kinds": [{"kind": "dev", "target": None}]},
                        {"pkg": registry_id, "name": "serde", "dep_kinds": [{"kind": None, "target": None}]},
                    ],
                },
                {
                    "id": dep_id,
                    "features": [],
                    "deps": [
                        {"pkg": transitive_dev_id, "name": "transitive-test-only", "dep_kinds": [{"kind": "dev", "target": None}]},
                    ],
                },
                {"id": dev_id, "features": [], "deps": []},
                {"id": registry_id, "features": ["default"], "deps": []},
            ]},
        }
        checksum_a = "a" * 64
        lock_a = (
            'version = 4\n\n[[package]]\nname = "serde"\nversion = "1.0.0"\n'
            'source = "registry+https://github.com/rust-lang/crates.io-index"\n'
            f'checksum = "{checksum_a}"\n'
        ).encode()
        graph = _selected_graph(metadata, "aarch64-apple-darwin", lock_bytes=lock_a)
        identities = {row["identity"] for row in graph["packages"]}
        self.assertEqual(len(identities), 4)
        self.assertIn("board-vm-client|0.1.0|path:board-vm-client|", identities)
        self.assertIn("board-vm-bluetooth|0.1.0|path:board-vm-bluetooth|", identities)
        self.assertIn("not-in-closure|0.1.0|path:not-in-closure|", identities)
        self.assertIn(
            f"serde|1.0.0|registry+https://github.com/rust-lang/crates.io-index|{checksum_a}",
            identities,
        )
        self.assertNotIn("transitive-test-only|0.1.0|path:transitive-test-only|", identities)
        self.assertEqual(graph["selected_test"]["name"], TEST_TARGET)
        checksum_b = "b" * 64
        lock_b = lock_a.replace(checksum_a.encode(), checksum_b.encode())
        changed_graph = _selected_graph(metadata, "aarch64-apple-darwin", lock_bytes=lock_b)
        self.assertNotEqual(graph, changed_graph)
        with self.assertRaises(RuntimeError):
            _selected_graph(metadata, "aarch64-apple-darwin", lock_bytes=b"version = 4\n")
        lock_without_checksum = lock_a.replace(f'checksum = "{checksum_a}"\n'.encode(), b"")
        with self.assertRaisesRegex(RuntimeError, "lacks a SHA-256 checksum"):
            _selected_graph(metadata, "aarch64-apple-darwin", lock_bytes=lock_without_checksum)

    def test_artifact_must_be_unique_and_inside_owned_target(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            target = Path(temp) / "target"
            executable = target / "debug/deps/macos_no_radio-test"
            executable.parent.mkdir(parents=True)
            executable.write_bytes(b"native executable stand-in")
            package_id = "path+file:///tmp/owned-copy/board-vm-bluetooth#0.1.0"
            expected_target = {
                "name": TEST_TARGET,
                "kind": ["test"],
                "crate_types": ["bin"],
                "required-features": ["macos-no-radio-tests"],
                "src_path": str(Path(temp) / "owned-copy/tests/macos_no_radio.rs"),
            }
            event = {
                "reason": "compiler-artifact",
                "package_id": package_id,
                "target": expected_target,
                "features": ["macos-no-radio-tests"],
                "executable": str(executable),
            }
            path, reported_id = _artifact_path(json.dumps(event), target, package_id, expected_target)
            self.assertEqual(path, executable.resolve())
            self.assertEqual(reported_id, package_id)
            with self.assertRaises(RuntimeError):
                _artifact_path(json.dumps(event) + "\n" + json.dumps(event), target, package_id, expected_target)
            outside = dict(event, executable=str(Path(temp) / "outside"))
            with self.assertRaises(RuntimeError):
                _artifact_path(json.dumps(outside), target, package_id, expected_target)
            wrong_package = dict(event, package_id="path+file:///copy#0.2.0")
            with self.assertRaises(RuntimeError):
                _artifact_path(json.dumps(wrong_package), target, package_id, expected_target)
            wrong_feature = dict(event, features=[])
            with self.assertRaises(RuntimeError):
                _artifact_path(json.dumps(wrong_feature), target, package_id, expected_target)


if __name__ == "__main__":
    unittest.main()
