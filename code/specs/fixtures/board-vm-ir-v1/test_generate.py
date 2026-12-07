"""Checks the independent Board VM IR TFV fixture producer."""
from __future__ import annotations

import contextlib
import hashlib
import importlib.util
import io
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

SCRIPT = Path(__file__).with_name("generate.py")
SPEC = importlib.util.spec_from_file_location("board_vm_ir_fixture_generator", SCRIPT)
assert SPEC is not None and SPEC.loader is not None
GENERATOR = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(GENERATOR)


class FixtureGeneratorTests(unittest.TestCase):
    def run_entrypoint(self, directory: Path) -> subprocess.CompletedProcess[str]:
        command = [sys.executable]
        coverage_config = os.environ.get("BVM_IR_COVERAGE_RC")
        if coverage_config:
            command.extend(["-m", "coverage", "run", "--rcfile", coverage_config, "--parallel-mode"])
        command.extend([str(SCRIPT), "--check", "--fixture-dir", str(directory)])
        return subprocess.run(
            command,
            check=False,
            capture_output=True,
            text=True,
            timeout=30,
        )

    def run_main(self, directory: Path, *, check: bool) -> tuple[int, str]:
        args = ["generate.py"] + (["--check"] if check else [])
        with patch.object(GENERATOR, "FIXTURE_DIR", directory), patch.object(sys, "argv", args):
            with contextlib.redirect_stdout(io.StringIO()) as output:
                result = GENERATOR.main()
        return result, output.getvalue()

    def test_call_domains_have_exact_rows_and_pins(self) -> None:
        expected = {
            "call-u8.tfv": (256, "b002d7963c83a627a99bb3f2678ed4cab97f1fcd955ee98460e72557a034cf6b"),
            "call-u16.tfv": (65536, "19fcc3a757e2c90430f3aad5406413f5f2e6432b56f6587717d2e464f78be858"),
        }
        for name, (rows, digest) in expected.items():
            with self.subTest(name=name):
                content = GENERATOR.expected_tables()[name]
                self.assertEqual(hashlib.sha256(content).hexdigest(), digest)
                self.assertEqual(len(content.decode("ascii").splitlines()), rows + 1)
                self.assertTrue(content.startswith(b"tfv 1\n"))

    def test_table_values_are_independently_spelled_in_order(self) -> None:
        call_u8 = GENERATOR.expected_tables()["call-u8.tfv"].decode("ascii").splitlines()
        self.assertEqual(
            call_u8[1],
            "call-0 R2 Kop L2 S43616c6c5538 L1 I0 Kwant L1 I0",
        )
        self.assertEqual(
            call_u8[-1],
            "call-255 R2 Kop L2 S43616c6c5538 L1 I255 Kwant L1 I255",
        )
        call_u16 = GENERATOR.expected_tables()["call-u16.tfv"].decode("ascii").splitlines()
        self.assertEqual(
            call_u16[-1],
            "call-65535 R2 Kop L2 S43616c6c553136 L1 I65535 Kwant L1 I65535",
        )

    def test_committed_tables_match_the_independent_producer(self) -> None:
        for name, expected in GENERATOR.expected_tables().items():
            with self.subTest(name=name):
                self.assertEqual((GENERATOR.FIXTURE_DIR / name).read_bytes(), expected)

    def test_write_entrypoint_emits_both_exact_tables(self) -> None:
        with tempfile.TemporaryDirectory(prefix="board-vm-ir-fixture-write-") as temporary:
            directory = Path(temporary)
            status, output = self.run_main(directory, check=False)
            self.assertEqual(status, 0, output)
            for name, expected in GENERATOR.expected_tables().items():
                self.assertEqual((directory / name).read_bytes(), expected)
            self.assertIn("wrote call-u8.tfv", output)
            self.assertIn("wrote call-u16.tfv", output)

    def test_entrypoint_check_refuses_a_missing_table_without_creating_it(self) -> None:
        with tempfile.TemporaryDirectory(prefix="board-vm-ir-fixture-check-") as temporary:
            directory = Path(temporary)
            for name, expected in GENERATOR.expected_tables().items():
                (directory / name).write_bytes(expected)
            missing = directory / "call-u8.tfv"
            missing.unlink()
            preserved = (directory / "call-u16.tfv").read_bytes()

            result = self.run_entrypoint(directory)

            self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
            self.assertIn("stale or missing fixture", result.stdout)
            self.assertFalse(missing.exists(), "--check must not repair a missing table")
            self.assertEqual((directory / "call-u16.tfv").read_bytes(), preserved)

    def test_entrypoint_check_refuses_truncated_duplicated_and_corrupt_rows_without_repair(self) -> None:
        cases = {
            "truncated": lambda data: b"\n".join(data.splitlines()[:-1]) + b"\n",
            "duplicated": lambda data: data + data.splitlines()[-1] + b"\n",
            "corrupt": lambda data: data.replace(b"call-0 ", b"call-9 ", 1),
        }
        expected = GENERATOR.expected_tables()["call-u8.tfv"]
        for label, mutate in cases.items():
            with self.subTest(case=label), tempfile.TemporaryDirectory(prefix="board-vm-ir-fixture-check-") as temporary:
                directory = Path(temporary)
                for name, content in GENERATOR.expected_tables().items():
                    (directory / name).write_bytes(content)
                damaged = mutate(expected)
                self.assertNotEqual(damaged, expected)
                fixture = directory / "call-u8.tfv"
                fixture.write_bytes(damaged)
                preserved_u16 = (directory / "call-u16.tfv").read_bytes()

                result = self.run_entrypoint(directory)

                self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
                self.assertIn("stale or missing fixture", result.stdout)
                self.assertEqual(fixture.read_bytes(), damaged, "--check must not overwrite corrupt rows")
                self.assertEqual((directory / "call-u16.tfv").read_bytes(), preserved_u16)


if __name__ == "__main__":
    unittest.main()
