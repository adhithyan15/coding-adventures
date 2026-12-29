#!/usr/bin/env python3
"""Finite tests for the BLE waiter-control graph and result gate."""

from __future__ import annotations

import ast
import importlib
import io
import json
import os
import shutil
import subprocess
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
    _cargo_command,
    _control_outcome,
    _copy_closure,
    _refresh_copy_manifest,
    _repository_root_from_script_path,
    _selected_graph,
    _verify_copy_pair,
)


def init_disposable_git_repository(git, root):
    subprocess.run([git, "init", "--quiet"], cwd=root, check=True)
    for key, value in (("maintenance.auto", "false"), ("gc.auto", "0")):
        subprocess.run([git, "config", "--local", key, value], cwd=root, check=True)
        record = subprocess.check_output(
            [git, "config", "--show-origin", "--local", "--get", key],
            cwd=root,
            text=True,
        ).rstrip("\r\n")
        origin, separator, actual_value = record.partition("\t")
        if not separator or not origin.startswith("file:"):
            raise RuntimeError(f"Git did not report a file origin for local {key}")
        origin_path_text = origin.removeprefix("file:")
        if origin_path_text.startswith('"') and origin_path_text.endswith('"'):
            origin_path_text = json.loads(origin_path_text)
        origin_path = Path(origin_path_text)
        if not origin_path.is_absolute():
            origin_path = root / origin_path
        config_path = Path(subprocess.check_output(
            [git, "rev-parse", "--git-path", "config"], cwd=root, text=True
        ).strip())
        if not config_path.is_absolute():
            config_path = root / config_path
        if origin_path.resolve() != config_path.resolve() or actual_value != value:
            raise RuntimeError(f"Git fixture {key} is not set to its expected repository-local value")


class ScriptEntryRootTests(unittest.TestCase):
    def test_nested_build_spelling_finds_pinned_supervisor_blob(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            repo = Path(temp).resolve()
            package = repo / "code/packages/rust/board-vm-bluetooth"
            package.mkdir(parents=True)
            script = repo / "code/scripts/board_vm_bluetooth_write_controls.py"
            script.parent.mkdir(parents=True, exist_ok=True)
            script.write_text("# test entry\n", encoding="utf-8")
            supervisor = repo / "code/scripts/warrant_negctl.py"
            supervisor.write_text("# pinned supervisor\n", encoding="utf-8")
            git = shutil.which("git")
            self.assertIsNotNone(git, "Git is required for the nested BUILD-spelling fixture")
            init_disposable_git_repository(git, repo)
            subprocess.run([git, "config", "user.email", "test@example.invalid"], cwd=repo, check=True)
            subprocess.run([git, "config", "user.name", "Test"], cwd=repo, check=True)
            subprocess.run([git, "add", "code/scripts"], cwd=repo, check=True)
            subprocess.run([git, "commit", "-qm", "pin supervisor fixture"], cwd=repo, check=True)
            commit = subprocess.check_output([git, "rev-parse", "HEAD"], cwd=repo, text=True).strip()
            git_path = Path(git).resolve()
            with (
                mock.patch.object(gate, "_GIT_PATH", git_path),
                mock.patch.object(gate, "_GIT_SHA256", gate._hash_file(git_path)),
            ):
                entry_root = _repository_root_from_script_path(
                    package / "../../../scripts/board_vm_bluetooth_write_controls.py"
                )
                self.assertEqual(entry_root, repo)
                self.assertEqual(
                    gate._git_tree_entry_at(entry_root, commit, "code/scripts/warrant_negctl.py")[1],
                    "blob",
                )


class CommandReceiptTests(unittest.TestCase):
    def test_failed_command_is_durably_recorded_before_error(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            receipt_root = Path(temp).resolve()
            with (
                mock.patch.object(gate, "_ACTIVE_RECEIPT_DIR", receipt_root),
                mock.patch.object(gate, "_COMMAND_SEQUENCE", 0),
                mock.patch.object(gate, "_run", return_value=(17, "raw stdout", "raw stderr", None, False)),
                self.assertRaises(RuntimeError),
            ):
                gate._checked_run(["cargo", "test"], Path(temp).resolve(), 1)
            receipt = json.loads((receipt_root / "commands/001-cargo.json").read_text())
            self.assertEqual(receipt["returncode"], 17)
            self.assertEqual(receipt["stdout"], "raw stdout")
            self.assertEqual(receipt["stderr"], "raw stderr")

    def test_failed_named_metadata_command_keeps_its_phase_label(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            receipt_root = Path(temp).resolve()
            with (
                mock.patch.object(gate, "_ACTIVE_RECEIPT_DIR", receipt_root),
                mock.patch.object(gate, "_COMMAND_SEQUENCE", 0),
                mock.patch.object(gate, "_run", return_value=(101, "", "offline cache miss", None, False)),
                self.assertRaises(RuntimeError),
            ):
                gate._checked_run(
                    ["cargo", "metadata", "--offline"],
                    Path(temp).resolve(),
                    gate.TIMEOUT_SECONDS,
                    label="metadata-offline",
                )
            receipt = json.loads(
                (receipt_root / "commands/001-metadata-offline.json").read_text()
            )
            self.assertEqual(receipt["label"], "metadata-offline")
            self.assertEqual(receipt["returncode"], 101)


class SelectedOfflineMetadataTests(unittest.TestCase):
    @staticmethod
    def _cargo_result(stdout: str = "{}") -> tuple[str, dict[str, Any]]:
        return stdout, {"stdout": stdout, "stderr": "", "returncode": 0}

    def test_one_cold_locked_offline_query_uses_selected_host_and_label(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            repo = Path(temp).resolve()
            rust_root = repo / "code/packages/rust"
            rust_root.mkdir(parents=True)
            checked_run = mock.Mock(return_value=self._cargo_result())
            graph = {"target_triple": "aarch64-apple-darwin", "packages": []}
            with (
                mock.patch.object(gate, "_checked_run", checked_run),
                mock.patch.object(gate, "_selected_graph", return_value=graph),
                mock.patch.object(gate, "_CARGO_PATH", Path("/pinned/cargo")),
            ):
                metadata, receipt = gate._verified_cargo_metadata(
                    repo, rust_root, "aarch64-apple-darwin", b"locked bytes"
                )
            argv = checked_run.call_args.args[0]
            self.assertEqual(argv[0], str(Path("/pinned/cargo")))
            self.assertIn("--locked", argv)
            self.assertIn("--offline", argv)
            self.assertEqual(argv[argv.index("--filter-platform") + 1], "aarch64-apple-darwin")
            self.assertEqual(checked_run.call_args.kwargs["label"], "metadata-canonical")
            self.assertEqual(metadata, {})
            self.assertEqual(receipt["selected_graph_sha256"], gate._sha256(gate._json_bytes(graph)))

    def test_build_uses_same_resolved_host_as_metadata_filter(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            rust_root = root / "code/packages/rust"
            with (
                mock.patch.object(gate, "_CARGO_PATH", Path("/pin/bin/cargo")),
                mock.patch.object(gate, "_RESOLVED_HOST", "aarch64-apple-darwin"),
            ):
                argv = _cargo_command(root, root / "target", rust_root)
            self.assertEqual(argv[0], str(Path("/pin/bin/cargo")))
            self.assertEqual(argv[argv.index("--target") + 1], "aarch64-apple-darwin")
            self.assertIn("--locked", argv)
            self.assertIn("--offline", argv)

    def test_members_and_lock_projection_retain_only_declared_local_identity(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            rust_root = root / "rust"
            rust_root.mkdir()
            package = rust_root / PACKAGE
            package.mkdir()
            (package / "Cargo.toml").write_text(
                '[package]\nname="board-vm-bluetooth"\nversion="0.1.0"\n',
                encoding="utf-8",
            )
            manifest = b'[workspace]\nresolver = "2"\nexclude = ["os-kernel"]\nmembers = ["old"]\n'
            projected = gate._project_workspace_manifest(manifest, [package], rust_root)
            self.assertIn(b'exclude = ["os-kernel"]', projected)
            self.assertIn(b'"board-vm-bluetooth"', projected)
            lock = (
                b'version = 4\n\n[[package]]\nname = "unrelated"\nversion = "9"\n\n'
                b'[[package]]\nname = "board-vm-bluetooth"\nversion = "0.1.0"\n'
            )
            selected, rows = gate._project_local_lock(lock, [package])
            self.assertNotIn(b'unrelated', selected)
            self.assertIn(b'board-vm-bluetooth', selected)
            self.assertEqual(rows[0]["workspace_path"], PACKAGE)

    def test_git_source_admission_accepts_regular_modes_and_rejects_links_or_submodules(self) -> None:
        blob = "a" * 40
        for mode in ("100644", "100755"):
            with self.subTest(mode=mode):
                self.assertEqual(
                    gate._validate_git_blob_entry(
                        f"{mode} blob {blob}\tcode/scripts/warrant_negctl.py".encode(),
                        "code/scripts/warrant_negctl.py",
                    ),
                    (mode, blob),
                )
        for mode, kind in (("120000", "blob"), ("160000", "commit"), ("100640", "blob")):
            with self.subTest(mode=mode), self.assertRaisesRegex(RuntimeError, "not a regular Git blob"):
                gate._validate_git_blob_entry(
                    f"{mode} {kind} {blob}\tcode/scripts/warrant_negctl.py".encode(),
                    "code/scripts/warrant_negctl.py",
                )

    def test_supervisor_executes_admitted_git_bytes_after_path_changes(self) -> None:
        import shutil
        import subprocess

        git = shutil.which("git")
        self.assertIsNotNone(git)
        with tempfile.TemporaryDirectory() as temp:
            repo = Path(temp).resolve() / "repo"
            repo.mkdir()
            home = Path(temp).resolve() / "cargo-home"
            home.mkdir()
            source_path = repo / "code/scripts/warrant_negctl.py"
            source_path.parent.mkdir(parents=True)
            admitted_source = (
                b"from __future__ import annotations\n"
                b"from dataclasses import dataclass\n"
                b"@dataclass\n"
                b"class Label:\n"
                b"    value: str\n"
                b'SENTINEL = Label("admitted bytes").value\n'
                b'def run_command(argv, timeout=None): return 0, "", "", None, False\n'
            )
            source_path.write_bytes(admitted_source)
            source_path.chmod(0o755)
            init_disposable_git_repository(git, repo)
            subprocess.run([git, "config", "core.autocrlf", "false"], cwd=repo, check=True)
            subprocess.run([git, "config", "user.email", "test@example.invalid"], cwd=repo, check=True)
            subprocess.run([git, "config", "user.name", "Test"], cwd=repo, check=True)
            subprocess.run([git, "add", "code/scripts/warrant_negctl.py"], cwd=repo, check=True)
            # Set the admitted Git mode explicitly: Windows may not preserve
            # executable bits from chmod when core.filemode is disabled.
            subprocess.run(
                [git, "update-index", "--chmod=+x", "--", "code/scripts/warrant_negctl.py"],
                cwd=repo, check=True,
            )
            subprocess.run([git, "commit", "-qm", "admit test supervisor"], cwd=repo, check=True)
            commit = subprocess.check_output([git, "rev-parse", "HEAD"], cwd=repo, text=True).strip()
            with (
                mock.patch.object(gate, "_GIT_PATH", Path(git)),
                mock.patch.object(gate, "_GIT_SHA256", gate._hash_file(Path(git).resolve())),
                mock.patch.object(gate, "_CARGO_HOME", home),
                mock.patch.dict(sys.modules, {"warrant_negctl_admitted": None}),
            ):
                receipt = gate._admit_supervisor(repo, commit)
                self.assertIn("warrant_negctl_admitted", sys.modules)
                self.assertIsNone(sys.modules["warrant_negctl_admitted"])
                source_path.write_bytes(b'SENTINEL = "changed path"\n')
                self.assertEqual(gate._SUPERVISOR_RUN_COMMAND.__globals__["SENTINEL"], "admitted bytes")
            self.assertEqual(receipt["mode"], "100755")
            self.assertEqual(receipt["sha256"], gate._sha256(admitted_source))
            self.assertEqual(receipt["bytes"], str(len(admitted_source)))
            self.assertEqual(receipt["commit"], commit)

    def test_materialized_source_rejects_missing_or_extra_tracked_members(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            rows = [{"path": "tracked.txt", "mode": "100644", "bytes": 4,
                     "sha256": gate._sha256(b"data"), "git_blob": "blob"}]
            with self.assertRaisesRegex(RuntimeError, "missing=.*tracked.txt"):
                gate._verify_materialized_source_membership(root, rows)
            (root / "tracked.txt").write_bytes(b"data")
            gate._verify_materialized_source_membership(root, rows)
            (root / "extra.txt").write_text("extra", encoding="utf-8")
            with self.assertRaisesRegex(RuntimeError, "extra=.*extra.txt"):
                gate._verify_materialized_source_membership(root, rows)

    def test_projection_allows_only_exact_expected_mutant_source_delta(self) -> None:
        rows = [
            {"path": "code/packages/rust/Cargo.toml", "mode": "100644", "sha256": "workspace"},
            {"path": "code/packages/rust/Cargo.lock", "mode": "100644", "sha256": "lock"},
            {"path": MUTANT_REL.as_posix(), "mode": "100644", "sha256": "before"},
            {"path": f"code/packages/rust/{PACKAGE}/src/other.rs", "mode": "100644", "sha256": "other"},
        ]
        copy_info = {
            "workspace_manifest_sha256": "workspace-rewrite",
            "projected_lock_sha256": "lock-projection",
            "source_directories": [],
            "mutant": {"changed": True, "before_sha256": "before", "after_sha256": "approved-after"},
        }
        after = [
            {"path": row["path"], "mode": row["mode"], "sha256": row["sha256"]}
            for row in rows
        ]
        after[0]["sha256"] = "workspace-rewrite"
        after[1]["sha256"] = "lock-projection"
        after[2]["sha256"] = "approved-after"
        gate._verify_projection_source_membership(rows, [], after, copy_info, mutant=True)

        baseline_info = dict(copy_info, mutant={"changed": False, "before_sha256": "before", "after_sha256": "before"})
        baseline = [dict(row) for row in after]
        baseline[2]["sha256"] = "before"
        gate._verify_projection_source_membership(rows, [], baseline, baseline_info, mutant=False)

        missing_mutant = [dict(row) for row in after]
        missing_mutant[2]["sha256"] = "before"
        with self.assertRaisesRegex(RuntimeError, "membership mismatch"):
            gate._verify_projection_source_membership(rows, [], missing_mutant, copy_info, mutant=True)
        unexpected_same_file = [dict(row) for row in after]
        unexpected_same_file[2]["sha256"] = "unapproved-after"
        with self.assertRaisesRegex(RuntimeError, "membership mismatch"):
            gate._verify_projection_source_membership(rows, [], unexpected_same_file, copy_info, mutant=True)
        changed_other_file = [dict(row) for row in after]
        changed_other_file[3]["sha256"] = "unapproved-other"
        with self.assertRaisesRegex(RuntimeError, "membership mismatch"):
            gate._verify_projection_source_membership(rows, [], changed_other_file, copy_info, mutant=True)
        with self.assertRaisesRegex(RuntimeError, "did not change"):
            no_change = dict(copy_info, mutant={"changed": True, "before_sha256": "before", "after_sha256": "before"})
            gate._verify_projection_source_membership(rows, [], after, no_change, mutant=True)

    def test_git_materialization_discovers_pinned_manifests_and_ignores_worktree_changes(self) -> None:
        import shutil
        import subprocess

        git = shutil.which("git")
        self.assertIsNotNone(git)
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve() / "repo"
            root.mkdir()
            rust_root = root / "code/packages/rust"
            package = rust_root / PACKAGE
            dependency = rust_root / "board-vm-client"
            (package / "src").mkdir(parents=True)
            (dependency / "src").mkdir(parents=True)
            original_manifest = (
                '[package]\nname="board-vm-bluetooth"\nversion="0.1.0"\n'
                '[dependencies]\nboard-vm-client={path="../board-vm-client"}\n'
            )
            original_dependency_manifest = '[package]\nname="board-vm-client"\nversion="0.2.0"\n'
            (package / "Cargo.toml").write_text(original_manifest, encoding="utf-8")
            (package / "src/lib.rs").write_text("pub const VALUE: u8 = 3;\n", encoding="utf-8")
            mutant_source = package / "src/macos_core_bluetooth.rs"
            mutant_source.write_text(
                "fn deadline_expired() {\n" + _MUTANT_OLD + "\n}\n", encoding="utf-8"
            )
            (package / "BUILD").write_text("python3 controller.py\n", encoding="utf-8")
            (dependency / "Cargo.toml").write_text(
                '[package]\nname="board-vm-client"\nversion="0.2.0"\n', encoding="utf-8"
            )
            (dependency / "src/lib.rs").write_text("pub const CLIENT: u8 = 4;\n", encoding="utf-8")
            (rust_root / "Cargo.toml").write_text(
                '[workspace]\nresolver="2"\nmembers=["board-vm-bluetooth"]\n', encoding="utf-8"
            )
            (rust_root / "Cargo.lock").write_text(
                'version = 4\n\n[[package]]\nname = "board-vm-bluetooth"\n'
                'version = "0.1.0"\ndependencies = ["board-vm-client 0.2.0"]\n\n'
                '[[package]]\nname = "board-vm-client"\nversion = "0.2.0"\n',
                encoding="utf-8",
            )
            for relative in (
                "code/scripts/board_vm_bluetooth_write_controls.py",
                "code/scripts/tests/test_board_vm_bluetooth_write_controls.py",
                "code/scripts/warrant_negctl.py",
            ):
                file = root / relative
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_text("tracked gate input\n", encoding="utf-8")
            init_disposable_git_repository(git, root)
            subprocess.run([git, "config", "user.email", "test@example.invalid"], cwd=root, check=True)
            subprocess.run([git, "config", "user.name", "Test"], cwd=root, check=True)
            subprocess.run([git, "add", "."], cwd=root, check=True)
            subprocess.run([git, "commit", "-qm", "source inventory fixture"], cwd=root, check=True)
            commit = subprocess.check_output([git, "rev-parse", "HEAD"], cwd=root, text=True).strip()
            (package / "Cargo.toml").write_text(
                '[package]\nname="board-vm-bluetooth"\nversion="0.1.0"\n', encoding="utf-8"
            )
            home = Path(temp).resolve() / "cargo-home"
            home.mkdir()
            destination = Path(temp).resolve() / "materialized"
            with (
                mock.patch.object(gate, "_GIT_PATH", Path(git)),
                mock.patch.object(gate, "_GIT_SHA256", gate._hash_file(Path(git).resolve())),
                mock.patch.object(gate, "_CARGO_HOME", home),
            ):
                roots, rows, directories = gate._git_source_inputs(root, commit, destination)
                self.assertEqual(gate._git_candidate_package_paths(root, commit), [
                    "board-vm-bluetooth", "board-vm-client",
                ])
            self.assertEqual({path.name for path in roots}, {"board-vm-bluetooth", "board-vm-client"})
            pinned_manifest = destination / "code/packages/rust/board-vm-bluetooth/Cargo.toml"
            self.assertEqual(pinned_manifest.read_text(encoding="utf-8"), original_manifest)
            self.assertEqual((roots[0].parent / "board-vm-bluetooth/src/lib.rs").read_text(encoding="utf-8"),
                             "pub const VALUE: u8 = 3;\n")
            self.assertTrue(any(row["path"].endswith("src/lib.rs") for row in rows))
            gate._verify_materialized_source_membership(destination, rows, directories)
            lock_bytes = (destination / "code/packages/rust/Cargo.lock").read_bytes()
            projections = {}
            for name, mutant in (("canonical", False), ("baseline", False), ("mutant", True)):
                info = gate._copy_closure(
                    destination, Path(temp).resolve() / name, roots,
                    destination / "code/packages/rust", lock_bytes, mutant,
                    rows, directories,
                )
                gate._verify_projection_source_membership(
                    rows, directories, info["source_manifest"], info, mutant=mutant
                )
                projections[name] = info
            gate._verify_copy_pair(
                {"copy": projections["baseline"]}, {"copy": projections["mutant"]}
            )
            real_entry_at = gate._git_tree_entry_at
            def with_unsupported_toolchain(repo_path, commit_id, path, *, optional=False):
                if path == "rust-toolchain.toml":
                    raw = b"100644 blob " + b"b" * 40 + b"\trust-toolchain.toml"
                    return ("100644", "blob", "b" * 40, raw)
                return real_entry_at(repo_path, commit_id, path, optional=optional)
            with (
                mock.patch.object(gate, "_GIT_PATH", Path(git)),
                mock.patch.object(gate, "_GIT_SHA256", gate._hash_file(Path(git).resolve())),
                mock.patch.object(gate, "_git_tree_entry_at", side_effect=with_unsupported_toolchain),
                self.assertRaisesRegex(RuntimeError, "outside the declared BLE build-input set"),
            ):
                gate._git_source_inputs(root, commit, Path(temp).resolve() / "unsupported")
            (dependency / "Cargo.toml").write_text(
                '[package]\nname="board-vm-client"\nversion="0.2.0"\n'
                '[dependencies]\nserde="1"\n', encoding="utf-8"
            )
            subprocess.run([git, "add", "code/packages/rust/board-vm-client/Cargo.toml"], cwd=root, check=True)
            subprocess.run([git, "commit", "-qm", "external dependency fixture"], cwd=root, check=True)
            bad_commit = subprocess.check_output([git, "rev-parse", "HEAD"], cwd=root, text=True).strip()
            with (
                mock.patch.object(gate, "_GIT_PATH", Path(git)),
                mock.patch.object(gate, "_GIT_SHA256", gate._hash_file(Path(git).resolve())),
                mock.patch.object(gate, "_CARGO_HOME", home),
                self.assertRaisesRegex(RuntimeError, "non-local dependency"),
            ):
                gate._git_candidate_package_paths(root, bad_commit)
            (package / "Cargo.toml").write_text(original_manifest, encoding="utf-8")
            (dependency / "Cargo.toml").write_text(original_dependency_manifest, encoding="utf-8")
            subprocess.run([git, "add", "code/packages/rust/board-vm-client/Cargo.toml"], cwd=root, check=True)
            subprocess.run([git, "commit", "-qm", "restore local dependency fixture"], cwd=root, check=True)
            directory_child = root / "rust-toolchain/child"
            directory_child.parent.mkdir(parents=True)
            directory_child.write_text("unsupported directory input\n", encoding="utf-8")
            subprocess.run([git, "add", "rust-toolchain/child"], cwd=root, check=True)
            subprocess.run([git, "commit", "-qm", "add unsupported toolchain directory"], cwd=root, check=True)
            directory_commit = subprocess.check_output([git, "rev-parse", "HEAD"], cwd=root, text=True).strip()
            with (
                mock.patch.object(gate, "_GIT_PATH", Path(git)),
                mock.patch.object(gate, "_GIT_SHA256", gate._hash_file(Path(git).resolve())),
                mock.patch.object(gate, "_CARGO_HOME", home),
                self.assertRaisesRegex(RuntimeError, "outside the declared BLE build-input set"),
            ):
                gate._git_source_inputs(root, directory_commit, Path(temp).resolve() / "unsupported-tree")


class HermeticEnvironmentTests(unittest.TestCase):
    def test_default_rustup_home_is_validated(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            home = Path(temp).resolve()
            (home / ".rustup").mkdir()
            self.assertEqual(gate._resolve_rustup_home(None, home), (home / ".rustup").resolve())
            with self.assertRaisesRegex(RuntimeError, "Rustup home is missing"):
                gate._resolve_rustup_home(None, home / "missing")

    def test_symlinked_repository_or_receipt_ancestor_is_refused(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            real = root / "real"
            real.mkdir()
            alias = root / "alias"
            alias.symlink_to(real, target_is_directory=True)
            with self.assertRaisesRegex(RuntimeError, "symlink path ancestor"):
                gate._reject_symlink_ancestors(alias / ".tools/receipts/run")
            gate._reject_symlink_ancestors(real / ".tools/receipts/run")

    def test_owned_receipt_path_filter_does_not_drop_similar_unowned_paths(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            owned = root / ".tools/receipts/controller/run-one"
            status = (
                "?? .tools/receipts/controller/run-one/log.txt\0"
                "?? .tools/receipts/controller-two/run-one/log.txt\0"
                " M .tools/receipts/controller/tracked.txt\0"
            )
            with (
                mock.patch.object(gate, "_GIT_PATH", Path("/pin/bin/git")),
                mock.patch.object(gate, "_assert_git_pin"),
                mock.patch.object(gate, "_checked_run", return_value=(status, {})),
            ):
                value, _digest = gate._candidate_status(root, owned)
            self.assertEqual(
                value,
                "?? .tools/receipts/controller-two/run-one/log.txt\n"
                " M .tools/receipts/controller/tracked.txt\n",
            )

    def test_apple_toolchain_uses_trusted_system_xcrun_and_rejects_redirect(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            developer = root / "Developer"
            sdk = root / "SDK"
            clang = developer / "Toolchains/clang"
            developer.mkdir()
            sdk.mkdir()
            clang.parent.mkdir(parents=True)
            clang.write_bytes(b"trusted test clang")
            results = [
                mock.Mock(returncode=0, stdout=(str(developer) + "\n").encode(), stderr=b""),
                mock.Mock(returncode=0, stdout=(str(sdk) + "\n").encode(), stderr=b""),
                mock.Mock(returncode=0, stdout=(str(clang) + "\n").encode(), stderr=b""),
            ]
            real_is_file = Path.is_file
            def is_file(path: Path) -> bool:
                return path == Path("/usr/bin/xcrun") or real_is_file(path)
            with (
                mock.patch.object(gate.sys, "platform", "darwin"),
                mock.patch.dict(os.environ, {}, clear=True),
                mock.patch.object(Path, "is_file", is_file),
                mock.patch.object(gate.subprocess, "run", side_effect=results) as run,
                mock.patch.object(gate, "_APPLE_ENV", {}),
                mock.patch.object(gate, "_APPLE_LINKER", None),
            ):
                receipt = gate._prepare_apple_toolchain()
                self.assertEqual(gate._APPLE_ENV["SDKROOT"], str(sdk.resolve()))
            self.assertEqual(receipt["xcrun"], str(Path("/usr/bin/xcrun")))
            self.assertEqual(run.call_args_list[1].args[0], [str(Path("/usr/bin/xcrun")), "--sdk", "macosx", "--show-sdk-path"])
            self.assertIn("--sdk", run.call_args_list[2].args[0])

            redirected_sdk = root / "redirected-sdk"
            redirected_sdk.mkdir()
            with (
                mock.patch.object(gate.sys, "platform", "darwin"),
                mock.patch.dict(os.environ, {"SDKROOT": str(redirected_sdk)}, clear=True),
                mock.patch.object(Path, "is_file", is_file),
                mock.patch.object(gate.subprocess, "run", side_effect=results[:2]) as redirect_run,
                mock.patch.object(gate, "_APPLE_ENV", {}),
                mock.patch.object(gate, "_APPLE_LINKER", None),
                self.assertRaisesRegex(RuntimeError, "SDKROOT differs from the installed macOS SDK"),
            ):
                gate._prepare_apple_toolchain()
            self.assertEqual(redirect_run.call_count, 2)

    def test_metadata_only_main_prints_resolver_identity_not_native_target(self) -> None:
        output = io.StringIO()
        result = {
            "receipt": "/receipts/latest.json", "graph_packages": 7,
            "filter_target": "aarch64-apple-darwin", "rustc_host": "x86_64-unknown-linux-gnu",
        }
        with (
            mock.patch.object(sys, "argv", ["controller.py", "--metadata-only"]),
            mock.patch.object(sys, "platform", "linux"),
            mock.patch.object(gate, "run_gate", return_value=result),
            mock.patch("sys.stdout", output),
        ):
            self.assertEqual(gate.main(), 0)
        self.assertIn("BVMS58_SELECTED_METADATA=PASS", output.getvalue())
        self.assertIn("host=x86_64-unknown-linux-gnu", output.getvalue())
        self.assertIn("filter_target=aarch64-apple-darwin", output.getvalue())
        self.assertNotIn("BVMS58_NATIVE_WAITER_CONTROL=PASS", output.getvalue())

    def test_child_environment_drops_ambient_flags_and_pins_ci_profile(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            pinned_cargo = root / "pin" / "bin" / "cargo"
            pinned_rustc = root / "pin" / "bin" / "rustc"
            with (
                mock.patch.dict(os.environ, {
                    "RUSTFLAGS": "--cfg hostile", "CARGO_BUILD_TARGET": "foreign",
                    "CARGO_PROFILE_DEV_DEBUG": "full", "LD_PRELOAD": "/tmp/evil.so",
                    "GIT_CONFIG_COUNT": "1", "DEVELOPER_DIR": "/xcode",
                    "SDKROOT": "/sdk",
                }, clear=True),
                mock.patch.object(gate, "_CARGO_PATH", pinned_cargo),
                mock.patch.object(gate, "_RUSTC_PATH", pinned_rustc),
                mock.patch.object(gate, "_GIT_PATH", Path("/pin/bin/git")),
                mock.patch.object(gate, "_CARGO_HOME", root / "cargo-home"),
                mock.patch.object(gate, "_RUSTUP_HOME", root / "rustup-home"),
            ):
                env = gate._child_environment(
                    [os.fspath(pinned_cargo), "test"], root,
                    target_dir=root / "target",
                )
            self.assertEqual(env["RUSTC"], os.fspath(pinned_rustc.absolute()))
            self.assertEqual(env["RUSTUP_HOME"], str(root / "rustup-home"))
            self.assertEqual(env["CARGO_PROFILE_DEV_DEBUG"], "line-tables-only")
            self.assertEqual(env["CARGO_NET_OFFLINE"], "true")
            self.assertNotIn("RUSTFLAGS", env)
            self.assertNotIn("CARGO_BUILD_TARGET", env)
            self.assertNotIn("LD_PRELOAD", env)
            self.assertNotIn("GIT_CONFIG_COUNT", env)

    def test_git_context_drops_ambient_redirects_and_config_overrides(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            with (
                mock.patch.dict(os.environ, {
                    "GIT_DIR": "/attacker/repo", "GIT_WORK_TREE": "/attacker/tree",
                    "GIT_CONFIG_COUNT": "1", "GIT_CONFIG_KEY_0": "url.bad.insteadOf",
                    "GIT_CONFIG_VALUE_0": "https://bad/",
                }, clear=True),
                mock.patch.object(gate, "_GIT_PATH", Path("/pin/bin/git")),
                mock.patch.object(gate, "_CARGO_HOME", Path(temp).resolve()),
            ):
                env = gate._git_environment(Path(temp).resolve())
            self.assertNotIn("GIT_DIR", env)
            self.assertNotIn("GIT_WORK_TREE", env)
            self.assertNotIn("GIT_CONFIG_COUNT", env)
            self.assertEqual(env["GIT_CONFIG_NOSYSTEM"], "1")

    def test_cargo_config_inventory_rejects_unreviewed_ancestor_config(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            cwd = root / "work"
            cwd.mkdir()
            (root / ".cargo").mkdir()
            (root / ".cargo/config.toml").write_text("[net] offline = true\n", encoding="utf-8")
            with self.assertRaisesRegex(RuntimeError, "unapproved ancestor Cargo config"):
                gate._cargo_config_inventory(cwd, None)

    def test_cargo_config_inventory_requires_exact_cwd_config_and_rejects_home_config(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            cwd = root / "work"
            home = root / "cargo-home"
            (cwd / ".cargo").mkdir(parents=True)
            home.mkdir()
            local = cwd / ".cargo/config.toml"
            local.write_text("[net]\noffline = true\n", encoding="utf-8")
            digest = gate._hash_file(local)
            with mock.patch.object(gate, "_APPROVED_CARGO_CONFIGS", {str(cwd): {".cargo/config.toml": digest}}):
                rows = gate._cargo_config_inventory(cwd, home)
                self.assertEqual({row["path"] for row in rows}, {str(local)})
                local.write_text("[net]\noffline = false\n", encoding="utf-8")
                with self.assertRaisesRegex(RuntimeError, "not an exact admitted input"):
                    gate._cargo_config_inventory(cwd, home)
            local.unlink()
            with (
                self.assertRaisesRegex(RuntimeError, "cwd config presence/hash drift"),
                mock.patch.object(gate, "_APPROVED_CARGO_CONFIGS", {str(cwd): {".cargo/config.toml": digest}}),
            ):
                gate._cargo_config_inventory(cwd, home)
            home_config = home / "config.toml"
            home_config.write_text("[term]\ncolor = \"never\"\n", encoding="utf-8")
            with self.assertRaisesRegex(RuntimeError, "private Cargo home must contain no config"):
                gate._cargo_config_inventory(cwd, home)
            home_config.unlink()
            local.write_text("[net]\noffline = true\n", encoding="utf-8")
            with (
                mock.patch.object(gate, "_hash_file", side_effect=PermissionError("denied")),
                self.assertRaisesRegex(RuntimeError, "could not read existing Cargo config"),
                mock.patch.object(gate, "_APPROVED_CARGO_CONFIGS", {str(cwd): {".cargo/config.toml": digest}}),
            ):
                gate._cargo_config_inventory(cwd, home)

    def test_cargo_config_refusal_is_durable_and_precedes_command_launch(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
            cwd = root / "work"
            cwd.mkdir()
            (root / ".cargo").mkdir()
            (root / ".cargo/config.toml").write_text("[net]\noffline = true\n", encoding="utf-8")
            home = root / "cargo-home"
            home.mkdir()
            with (
                mock.patch.object(gate, "_CARGO_PATH", Path("/pin/bin/cargo")),
                mock.patch.object(gate, "_CARGO_HOME", home),
                mock.patch.object(gate, "_RUSTC_PATH", Path("/pin/bin/rustc")),
                mock.patch.object(gate, "_run") as run,
                mock.patch.object(gate, "_ACTIVE_RECEIPT_DIR", root / "receipts"),
                mock.patch.object(gate, "_COMMAND_SEQUENCE", 0),
                self.assertRaisesRegex(RuntimeError, "unapproved ancestor Cargo config"),
            ):
                gate._checked_run(["/pin/bin/cargo", "metadata"], cwd, 1)
            run.assert_not_called()
            receipt = json.loads((root / "receipts/commands/001-cargo-config-refusal.json").read_text())
            self.assertFalse(receipt["command_started"])
            self.assertIn("cargo_config_refusal", receipt)

    def test_unapproved_cwd_or_home_config_refuses_before_any_cargo_launch(self) -> None:
        for location in ("cwd", "home"):
            with self.subTest(location=location), tempfile.TemporaryDirectory() as temp:
                root = Path(temp).resolve()
                cwd = root / "source"
                cwd.mkdir()
                home = root / "cargo-home"
                home.mkdir()
                if location == "cwd":
                    (cwd / ".cargo").mkdir()
                    config = cwd / ".cargo/config.toml"
                else:
                    config = home / "config.toml"
                config.write_text("[net]\noffline = true\n", encoding="utf-8")
                with (
                    mock.patch.object(gate, "_CARGO_PATH", Path("/pin/bin/cargo")),
                    mock.patch.object(gate, "_CARGO_HOME", home),
                    mock.patch.object(gate, "_ACTIVE_RECEIPT_DIR", root / "receipts"),
                    mock.patch.object(gate, "_COMMAND_SEQUENCE", 0),
                    mock.patch.object(gate, "_run") as run,
                    self.assertRaises(RuntimeError),
                ):
                    gate._checked_run(["/pin/bin/cargo", "metadata"], cwd, 1)
                run.assert_not_called()
                refusal = json.loads((root / "receipts/commands/001-cargo-config-refusal.json").read_text())
                self.assertFalse(refusal["command_started"])
                self.assertIn("cargo_config_refusal", refusal)


class DeadlineControlTests(unittest.TestCase):
    def test_mutant_failure_keeps_distinct_baseline_receipt(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp).resolve()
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
                baseline = gate._run_control(executable, source, "baseline", False, {})
                with self.assertRaises(RuntimeError):
                    gate._run_control(executable, mutant_source, "mutant", True, {})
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
            root = Path(temp).resolve() / "checkout"
            rust_root = root / "code/packages/rust"
            package_root = rust_root / PACKAGE
            source_file = root / MUTANT_REL
            source_file.parent.mkdir(parents=True)
            package_root.mkdir(parents=True, exist_ok=True)
            (package_root / "Cargo.toml").write_text(
                '[package]\nname = "board-vm-bluetooth"\nversion = "0.1.0"\n',
                encoding="utf-8",
            )
            (rust_root / "Cargo.toml").write_text(
                '[workspace]\nresolver = "2"\nmembers = ["board-vm-bluetooth"]\n',
                encoding="utf-8",
            )
            lock = (
                b'version = 4\n\n[[package]]\nname = "board-vm-bluetooth"\n'
                b'version = "0.1.0"\n'
            )
            (rust_root / "Cargo.lock").write_bytes(lock)
            source_file.write_bytes(("before\n" + _MUTANT_OLD + "\nafter\n").encode("utf-8"))
            baseline = _copy_closure(
                root, Path(temp).resolve() / "baseline", [package_root], rust_root, lock, False
            )
            mutant = _copy_closure(
                root, Path(temp).resolve() / "mutant", [package_root], rust_root, lock, True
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
        candidates = {"board-vm-bluetooth", "board-vm-client", "not-in-closure"}
        graph = _selected_graph(
            metadata, "aarch64-apple-darwin", lock_bytes=lock_a, candidate_paths=candidates
        )
        identities = {row["identity"] for row in graph["packages"]}
        self.assertEqual(len(identities), 4)
        self.assertIn("board-vm-client|0.1.0|path:board-vm-client|", identities)
        self.assertIn("board-vm-bluetooth|0.1.0|path:board-vm-bluetooth|", identities)
        self.assertIn("not-in-closure|0.1.0|path:not-in-closure|", identities)
        self.assertIn(
            f"serde|1.0.0|registry+https://github.com/rust-lang/crates.io-index|{checksum_a}",
            identities,
        )
        with self.assertRaisesRegex(RuntimeError, "outside the admitted candidate closure"):
            _selected_graph(
                metadata, "aarch64-apple-darwin", lock_bytes=lock_a,
                candidate_paths={"board-vm-bluetooth"},
            )
        self.assertNotIn("transitive-test-only|0.1.0|path:transitive-test-only|", identities)
        self.assertEqual(graph["selected_test"]["name"], TEST_TARGET)
        checksum_b = "b" * 64
        lock_b = lock_a.replace(checksum_a.encode(), checksum_b.encode())
        changed_graph = _selected_graph(metadata, "aarch64-apple-darwin", lock_bytes=lock_b, candidate_paths=candidates)
        self.assertNotEqual(graph, changed_graph)
        with self.assertRaises(RuntimeError):
            _selected_graph(metadata, "aarch64-apple-darwin", lock_bytes=b"version = 4\n", candidate_paths=candidates)
        lock_without_checksum = lock_a.replace(f'checksum = "{checksum_a}"\n'.encode(), b"")
        with self.assertRaisesRegex(RuntimeError, "lacks a SHA-256 checksum"):
            _selected_graph(metadata, "aarch64-apple-darwin", lock_bytes=lock_without_checksum, candidate_paths=candidates)

    def test_artifact_must_be_unique_and_inside_owned_target(self) -> None:
        with tempfile.TemporaryDirectory() as temp:
            target = Path(temp).resolve() / "target"
            executable = target / "aarch64-apple-darwin/debug/deps/macos_no_radio-test"
            executable.parent.mkdir(parents=True)
            executable.write_bytes(b"native executable stand-in")
            package_id = "path+file:///tmp/owned-copy/board-vm-bluetooth#0.1.0"
            expected_target = {
                "name": TEST_TARGET,
                "kind": ["test"],
                "crate_types": ["bin"],
                "required-features": ["macos-no-radio-tests"],
                "src_path": str(Path(temp).resolve() / "owned-copy/tests/macos_no_radio.rs"),
            }
            event = {
                "reason": "compiler-artifact",
                "package_id": package_id,
                "target": expected_target,
                "features": ["macos-no-radio-tests"],
                "executable": str(executable),
            }
            with mock.patch.object(gate, "_RESOLVED_HOST", "aarch64-apple-darwin"):
                path, reported_id = _artifact_path(json.dumps(event), target, package_id, expected_target)
            self.assertEqual(path, executable.resolve())
            self.assertEqual(reported_id, package_id)
            with (
                self.assertRaises(RuntimeError),
                mock.patch.object(gate, "_RESOLVED_HOST", "aarch64-apple-darwin"),
            ):
                _artifact_path(json.dumps(event) + "\n" + json.dumps(event), target, package_id, expected_target)
            outside = dict(event, executable=str(Path(temp).resolve() / "outside"))
            with (
                self.assertRaises(RuntimeError),
                mock.patch.object(gate, "_RESOLVED_HOST", "aarch64-apple-darwin"),
            ):
                _artifact_path(json.dumps(outside), target, package_id, expected_target)
            wrong_package = dict(event, package_id="path+file:///copy#0.2.0")
            with (
                self.assertRaises(RuntimeError),
                mock.patch.object(gate, "_RESOLVED_HOST", "aarch64-apple-darwin"),
            ):
                _artifact_path(json.dumps(wrong_package), target, package_id, expected_target)
            wrong_feature = dict(event, features=[])
            with (
                self.assertRaises(RuntimeError),
                mock.patch.object(gate, "_RESOLVED_HOST", "aarch64-apple-darwin"),
            ):
                _artifact_path(json.dumps(wrong_feature), target, package_id, expected_target)


class OptimizedModeTests(unittest.TestCase):
    """``python -O`` deletes ``assert``, so no gate here may rest on one."""

    def test_the_gate_and_its_tests_have_no_assert_statements(self):
        for path in (Path(gate.__file__), Path(__file__)):
            tree = ast.parse(path.read_text(encoding="utf-8"))
            lines = [n.lineno for n in ast.walk(tree) if isinstance(n, ast.Assert)]
            self.assertEqual(lines, [], path.name)


if __name__ == "__main__":
    unittest.main()
