"""Fail-closed unit and isolated integration tests for the CRC mutant control."""
from __future__ import annotations

import importlib.util
import hashlib
import contextlib
import io
import json
import sys
import struct
import tempfile
import unittest
from unittest.mock import patch
from pathlib import Path

SCRIPT = Path(__file__).with_name("check_board_vm_crc_mutant.py")
SPEC = importlib.util.spec_from_file_location("crc_mutant", SCRIPT)
assert SPEC is not None and SPEC.loader is not None
MUTANT = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MUTANT)


class MutationHelperTests(unittest.TestCase):
    def test_exactly_one_production_anchor_is_required(self) -> None:
        self.assertEqual(MUTANT.mutate_source(MUTANT.SOURCE_OLD), MUTANT.SOURCE_NEW)
        with self.assertRaisesRegex(ValueError, "found 0"):
            MUTANT.mutate_source("no CRC expression")
        with self.assertRaisesRegex(ValueError, "found 2"):
            MUTANT.mutate_source(MUTANT.SOURCE_OLD + "\n" + MUTANT.SOURCE_OLD)

    def test_existing_judge_requires_a_named_failure_and_complete_plan(self) -> None:
        points = [
            "not ok 1 - warrant/board_vm_protocol/table/crc16_singletons",
            "ok 2 - warrant/board_vm_protocol/lemma/crc_model_step_forms_agree",
            "ok 3 - warrant/board_vm_protocol/negctl/table/crc16_ccitt_false/flip-result-bit",
            "ok 4 - warrant/board_vm_protocol/negctl/example/crc16_ccitt_false/flip-result-bit",
            "not ok 5 - warrant/board_vm_protocol/example/crc16_check",
            "ok 6 - warrant/board_vm_protocol/example/crc16_empty",
        ]
        complete = "TAP version 14\n1..6\n" + "\n".join(points) + "\n"
        self.assertEqual(MUTANT.semantic_problems(1, complete, ""), [])
        self.assertTrue(MUTANT.semantic_problems(1, "\n".join(points), ""))
        self.assertTrue(MUTANT.semantic_problems(1, "1..7\n" + "\n".join(points), ""))
        self.assertTrue(MUTANT.semantic_problems(1, "1..1\nBail out!\n", ""))
        self.assertTrue(MUTANT.semantic_problems(101, "", "error: failed to compile"))
        table_only = "1..1\nnot ok 1 - " + MUTANT.EXPECTED_TABLE + "\n"
        example_in_stderr = "not ok 5 - " + MUTANT.EXPECTED_EXAMPLE
        self.assertTrue(MUTANT.semantic_problems(1, table_only, example_in_stderr))
        wrong = complete.replace(MUTANT.EXPECTED_TABLE, MUTANT.EXPECTED_TABLE + "-wrong")
        self.assertTrue(MUTANT.semantic_problems(1, wrong, ""))

    def test_generated_assertion_failure_requires_exit_one_without_writer_diagnostic(self) -> None:
        points = [
            "not ok 1 - warrant/board_vm_protocol/negctl/table/crc16_ccitt_false/flip-result-bit",
            "ok 2 - warrant/board_vm_protocol/lemma/crc_model_step_forms_agree",
            "not ok 3 - warrant/board_vm_protocol/table/crc16_singletons",
            "not ok 4 - warrant/board_vm_protocol/negctl/example/crc16_ccitt_false/flip-result-bit",
            "not ok 5 - warrant/board_vm_protocol/example/crc16_check",
            "ok 6 - warrant/board_vm_protocol/example/crc16_empty",
        ]
        complete = "TAP version 14\n1..6\n" + "\n".join(points) + "\n"
        self.assertEqual(MUTANT.assertion_failure_problems(1, complete, ""), [])
        self.assertTrue(MUTANT.assertion_failure_problems(101, complete, ""))
        self.assertTrue(
            MUTANT.assertion_failure_problems(
                1,
                complete,
                MUTANT.MANIFEST_WRITE_DIAGNOSTIC + "\n",
            )
        )

    def test_source_framing_matches_pinned_v1_algorithm_and_all_rs_files(self) -> None:
        with tempfile.TemporaryDirectory(prefix="board-vm-source-hash-") as temp_name:
            src = Path(temp_name) / "src"
            (src / "nested").mkdir(parents=True)
            (src / "z.rs").write_bytes(b"z-source\n")
            (src / "nested" / "a.rs").write_bytes(b"a-source\n")
            (src / "ignored.txt").write_bytes(b"not Rust\n")
            files = [("nested/a.rs", b"a-source\n"), ("z.rs", b"z-source\n")]
            framed = bytearray(b"warrant-src-v1\0")
            framed.extend(struct.pack("<Q", len(files)))
            for name, content in files:
                path = name.encode("utf-8")
                framed.extend(struct.pack("<Q", len(path)))
                framed.extend(path)
                framed.extend(struct.pack("<Q", len(content)))
                framed.extend(content)
            self.assertEqual(MUTANT.source_sha256(src), hashlib.sha256(framed).hexdigest())

    def test_manifest_requires_exact_hashes_semantic_rows_and_pinned_cases(self) -> None:
        baseline = {
            "schema": "warrant-test-evidence-v1",
            "warrant_version": "v1",
            "module": "board_vm_protocol",
            "spec": MUTANT.SPEC_REL,
            "spec_sha256": "a" * 64,
            "source_sha256": "b" * 64,
            "evidence_seed": "seed-17",
        }
        mutant = dict(baseline)
        mutant["source_sha256"] = "c" * 64
        mutant["tests"] = [
            {
                "id": MUTANT.EXPECTED_TABLE,
                "kind": "table",
                "verdict": "fail",
                "cases": 256,
                "rows_pinned": 256,
                "table_sha256": MUTANT.APPROVED_TABLE_SHA256,
                "failed_rows": 3,
                "failed_ids": [],  # CI is permitted to redact row IDs.
            },
            {
                "id": MUTANT.EXPECTED_EXAMPLE,
                "kind": "example",
                "verdict": "fail",
                "cases": 1,
            },
        ]
        self.assertEqual(
            MUTANT.manifest_problems(
                baseline, mutant, "c" * 64, "a" * 64, {"byte-00", "byte-ff"}
            ),
            [],
        )
        bad_cases = {**mutant, "tests": [dict(mutant["tests"][0], cases=255), mutant["tests"][1]]}
        self.assertTrue(MUTANT.manifest_problems(baseline, bad_cases, "c" * 64, "a" * 64, {"byte-00"}))
        bad_pin = {**mutant, "tests": [dict(mutant["tests"][0], table_sha256="0" * 64), mutant["tests"][1]]}
        self.assertTrue(MUTANT.manifest_problems(baseline, bad_pin, "c" * 64, "a" * 64, {"byte-00"}))
        no_failures = {**mutant, "tests": [dict(mutant["tests"][0], failed_rows=0), mutant["tests"][1]]}
        self.assertTrue(MUTANT.manifest_problems(baseline, no_failures, "c" * 64, "a" * 64, {"byte-00"}))
        valid_ids = {**mutant, "tests": [dict(mutant["tests"][0], failed_ids=["vectors/crc16_singletons/byte-00"]), mutant["tests"][1]]}
        self.assertEqual(
            MUTANT.manifest_problems(
                baseline, valid_ids, "c" * 64, "a" * 64, {"byte-00", "byte-ff"}
            ),
            [],
        )
        invalid_ids = {**mutant, "tests": [dict(mutant["tests"][0], failed_ids=["not-a-tfv-key"]), mutant["tests"][1]]}
        self.assertTrue(MUTANT.manifest_problems(baseline, invalid_ids, "c" * 64, "a" * 64, {"byte-00"}))
        example_passes = {**mutant, "tests": [mutant["tests"][0], dict(mutant["tests"][1], verdict="pass")]}
        self.assertTrue(MUTANT.manifest_problems(baseline, example_passes, "c" * 64, "a" * 64, {"byte-00"}))
        wrong_hash = {**mutant, "source_sha256": "d" * 64}
        self.assertTrue(MUTANT.manifest_problems(baseline, wrong_hash, "c" * 64, "a" * 64, {"byte-00"}))
        wrong_spec = {**mutant, "spec_sha256": "e" * 64}
        self.assertTrue(MUTANT.manifest_problems(baseline, wrong_spec, "c" * 64, "a" * 64, {"byte-00"}))
        wrong_seed = {**mutant, "evidence_seed": "other"}
        self.assertTrue(MUTANT.manifest_problems(baseline, wrong_seed, "c" * 64, "a" * 64, {"byte-00"}))
        duplicate_table = {**mutant, "tests": [mutant["tests"][0], mutant["tests"][0], mutant["tests"][1]]}
        self.assertTrue(MUTANT.manifest_problems(baseline, duplicate_table, "c" * 64, "a" * 64, {"byte-00"}))


    def test_source_tree_rejects_non_directory_and_symlink_components(self) -> None:
        with tempfile.TemporaryDirectory(prefix="board-vm-source-hash-errors-") as temp_name:
            root = Path(temp_name)
            with self.assertRaisesRegex(ValueError, "regular directory"):
                MUTANT.source_sha256(root / "missing")
            src = root / "src"
            src.mkdir()
            target = root / "target.rs"
            target.write_text("fn target() {}\n", encoding="utf-8")
            link = src / "link.rs"
            try:
                link.symlink_to(target)
            except OSError as error:
                self.skipTest(f"symlink creation unavailable on this host: {error}")
            with self.assertRaisesRegex(ValueError, "symlink"):
                MUTANT.source_sha256(src)

    def test_copy_mutant_refuses_linked_write_targets_without_touching_sentinels(self) -> None:
        """Copied Cargo/source links must be rejected before a write can escape."""
        with tempfile.TemporaryDirectory(prefix="board-vm-copy-links-") as temp_name:
            base = Path(temp_name)
            cases = ("Cargo.toml", "src/lib.rs", "src")
            for case in cases:
                with self.subTest(case=case):
                    scenario = base / case.replace("/", "-")
                    crate = scenario / "crate"
                    rust_root = scenario / "rust"
                    mutant = scenario / "scratch" / "board-vm-protocol"
                    crate_src = crate / "src"
                    crate_src.mkdir(parents=True)
                    rust_root.mkdir(parents=True)
                    for dependency in ("sha256", "zeroize", "test-bootstrap"):
                        (rust_root / dependency).mkdir()
                    sentinel_bytes = b"external sentinel must remain unchanged\x00\xff"
                    (crate / "Cargo.toml").write_text("[package]\nname = 'test'\n", encoding="utf-8")
                    (crate_src / "lib.rs").write_text(MUTANT.SOURCE_OLD + "\n", encoding="utf-8")

                    try:
                        if case == "Cargo.toml":
                            sentinel = scenario / "sentinel"
                            sentinel.write_bytes(sentinel_bytes)
                            (crate / "Cargo.toml").unlink()
                            (crate / "Cargo.toml").symlink_to(sentinel)
                        elif case == "src/lib.rs":
                            sentinel = scenario / "sentinel"
                            sentinel.write_bytes(sentinel_bytes)
                            (crate_src / "lib.rs").unlink()
                            (crate_src / "lib.rs").symlink_to(sentinel)
                        else:
                            external_src = scenario / "external-src"
                            external_src.mkdir()
                            sentinel = external_src / "lib.rs"
                            sentinel.write_bytes(sentinel_bytes)
                            (crate_src / "lib.rs").unlink()
                            crate_src.rmdir()
                            (crate / "src").symlink_to(external_src, target_is_directory=True)
                    except OSError as error:
                        self.skipTest(f"symlink creation unavailable on this host: {error}")

                    with self.assertRaisesRegex(ValueError, "symlink or reparse point"):
                        MUTANT.copy_mutant_package(crate, mutant, rust_root)
                    self.assertEqual(sentinel.read_bytes(), sentinel_bytes)

    def test_owned_file_guard_rejects_escape_and_non_file_paths(self) -> None:
        with tempfile.TemporaryDirectory(prefix="board-vm-owned-paths-") as temp_name:
            base = Path(temp_name)
            root = base / "package"
            root.mkdir()
            regular = root / "regular"
            regular.write_bytes(b"parent")
            directory = root / "directory"
            directory.mkdir()
            with self.assertRaisesRegex(ValueError, "escapes"):
                MUTANT.require_owned_regular_file(root, base / "outside")
            with self.assertRaisesRegex(ValueError, "cannot be the package root"):
                MUTANT.require_owned_regular_file(root, root)
            with self.assertRaisesRegex(ValueError, "parent is not a regular directory"):
                MUTANT.require_owned_regular_file(root, regular / "child")
            with self.assertRaisesRegex(ValueError, "target is not a regular file"):
                MUTANT.require_owned_regular_file(root, directory)
            root_link = base / "package-link"
            try:
                root_link.symlink_to(root, target_is_directory=True)
            except OSError as error:
                self.skipTest(f"symlink creation unavailable on this host: {error}")
            with self.assertRaisesRegex(ValueError, "root is not a regular directory"):
                MUTANT.require_owned_regular_file(root_link, root_link / "regular")

    def test_table_key_reader_rejects_duplicate_and_missing_rows(self) -> None:
        with tempfile.TemporaryDirectory(prefix="board-vm-tfv-keys-") as temp_name:
            table = Path(temp_name) / "table.tfv"
            table.write_text("tfv 1\n# test\nrow R2 Ka X00 Kb I1\nrow R2 Ka X01 Kb I2\n", encoding="ascii")
            with self.assertRaisesRegex(ValueError, "missing or duplicated"):
                MUTANT._table_keys(table)
            table.write_text("tfv 1\n# test\nrow R2 Ka X00 Kb I1\n", encoding="ascii")
            with self.assertRaisesRegex(ValueError, "expected 256 unique"):
                MUTANT._table_keys(table)

    def test_committed_baseline_and_mutant_preflight_refuse_stale_inputs(self) -> None:
        crate = Path(__file__).resolve().parents[1] / "packages" / "rust" / "board-vm-protocol"
        current = json.loads((crate / "evidence" / "test-manifest.json").read_text(encoding="utf-8"))
        with patch.object(MUTANT, "run_command", return_value=(-1, "", "", "git missing", False)):
            with self.assertRaisesRegex(RuntimeError, "cannot read committed baseline"):
                MUTANT._committed_manifest(crate.parents[3])
        bad_hash = dict(current, source_sha256="short")
        with patch.object(MUTANT, "_committed_manifest", return_value=bad_hash):
            ok, detail = MUTANT.run_mutant(crate)
        self.assertFalse(ok)
        self.assertIn("64 lowercase hexadecimal", detail)
        with patch.object(MUTANT, "_committed_manifest", return_value=current), patch.object(
            MUTANT, "source_sha256", return_value="0" * 64
        ):
            ok, detail = MUTANT.run_mutant(crate)
        self.assertFalse(ok)
        self.assertIn("differs from committed baseline", detail)
        stale_spec = dict(current, spec_sha256="0" * 64)
        with patch.object(MUTANT, "_committed_manifest", return_value=stale_spec), patch.object(
            MUTANT, "source_sha256", return_value=current["source_sha256"]
        ):
            ok, detail = MUTANT.run_mutant(crate)
        self.assertFalse(ok)
        self.assertIn("spec_sha256", detail)

    def test_cli_main_requires_check_and_reports_mutation_result(self) -> None:
        with patch.object(sys, "argv", [str(SCRIPT)]), contextlib.redirect_stderr(io.StringIO()):
            with self.assertRaises(SystemExit):
                MUTANT.main()
        with patch.object(sys, "argv", [str(SCRIPT), "--check"]), patch.object(
            MUTANT, "run_mutant", return_value=(True, "semantic controls passed")
        ), contextlib.redirect_stdout(io.StringIO()) as output:
            self.assertEqual(MUTANT.main(), 0)
        self.assertIn("semantic controls passed", output.getvalue())
        with patch.object(sys, "argv", [str(SCRIPT), "--check"]), patch.object(
            MUTANT, "run_mutant", return_value=(False, "compile failure rejected")
        ), contextlib.redirect_stderr(io.StringIO()) as error:
            self.assertEqual(MUTANT.main(), 1)
        self.assertIn("compile failure rejected", error.getvalue())

    def test_isolated_real_mutation_passes_and_cleans_owned_temp_root(self) -> None:
        crate = Path(__file__).resolve().parents[1] / "packages" / "rust" / "board-vm-protocol"
        with tempfile.TemporaryDirectory(prefix="board-vm-mutant-test-") as parent:
            base = Path(parent).resolve(strict=True)
            real_parent = base / "real"
            real_parent.mkdir()
            alias = base / "alias"
            try:
                alias.symlink_to(real_parent, target_is_directory=True)
                temp_parent = alias
            except OSError:
                temp_parent = real_parent
            ok, detail = MUTANT.run_mutant(crate, temp_parent=temp_parent)
            self.assertEqual(list(temp_parent.iterdir()), [])
        self.assertTrue(ok, detail)
        self.assertIn("independent source framing", detail)
        self.assertIn("named semantic failures", detail)


if __name__ == "__main__":
    unittest.main()
