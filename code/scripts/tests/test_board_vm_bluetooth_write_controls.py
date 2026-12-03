#!/usr/bin/env python3
"""Finite tests for the BLE waiter-control graph and result gate."""

from __future__ import annotations

import importlib
import json
import sys
import tempfile
import unittest
from pathlib import Path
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


class DeadlineControlTests(unittest.TestCase):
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
