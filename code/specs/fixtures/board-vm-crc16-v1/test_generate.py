"""Fail-closed tests for the independent CRC TFV producer's real CLI path."""
from __future__ import annotations

import binascii
import hashlib
import importlib.util
import re
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from pathlib import Path
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
GEN_PATH = HERE / "generate.py"
SPEC_PATH = HERE.parents[1] / "board-vm-protocol.warrant"
SPEC = importlib.util.spec_from_file_location("board_vm_crc_fixture", GEN_PATH)
assert SPEC is not None and SPEC.loader is not None
GEN = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(GEN)


class FixtureTests(unittest.TestCase):
    def run_check(self, path: Path) -> tuple[int, str, str]:
        stdout = StringIO()
        stderr = StringIO()
        with (
            patch.object(GEN, "TABLE", path),
            patch.object(sys, "argv", ["generate.py", "--check"]),
            redirect_stdout(stdout),
            redirect_stderr(stderr),
        ):
            status = GEN.main()
        return status, stdout.getvalue(), stderr.getvalue()

    def test_table_is_complete_unique_and_independently_recomputed(self) -> None:
        data = GEN.render()
        lines = data.decode("ascii").splitlines()[2:]
        self.assertEqual(len(lines), 256)
        values: dict[int, int] = {}
        names: set[str] = set()
        for line in lines:
            match = re.fullmatch(
                r"(byte-[0-9a-f]{2}) R2 Kdata X([0-9a-f]{2}) Kcrc I([0-9]+)",
                line,
            )
            self.assertIsNotNone(match, line)
            assert match is not None
            name, byte_hex, crc_text = match.groups()
            value = int(byte_hex, 16)
            self.assertNotIn(name, names)
            self.assertNotIn(value, values)
            names.add(name)
            values[value] = int(crc_text)
            self.assertEqual(values[value], binascii.crc_hqx(bytes([value]), 0xFFFF))
        self.assertEqual(set(values), set(range(256)))

    def test_warrant_pin_matches_independent_fixture_bytes(self) -> None:
        digest = hashlib.sha256(GEN.render()).hexdigest()
        warrant = SPEC_PATH.read_text(encoding="utf-8")
        pin = re.search(r'sha256 b"([0-9a-f]{64})"', warrant)
        self.assertIsNotNone(pin)
        assert pin is not None
        self.assertEqual(pin.group(1), digest)

    def test_real_check_entrypoint_accepts_exact_fixture(self) -> None:
        expected = GEN.render()
        with tempfile.TemporaryDirectory(prefix="board-vm-fixture-check-") as temp_name:
            table = Path(temp_name) / "crc16-singletons.tfv"
            table.write_bytes(expected)
            status, stdout, stderr = self.run_check(table)
        self.assertEqual(status, 0, stderr)
        self.assertIn("current (256 rows, sha256", stdout)
        self.assertEqual(stderr, "")

    def test_real_generator_entrypoint_writes_expected_fixture(self) -> None:
        with tempfile.TemporaryDirectory(prefix="board-vm-fixture-generate-") as temp_name:
            table = Path(temp_name) / "crc16-singletons.tfv"
            stdout = StringIO()
            with (
                patch.object(GEN, "TABLE", table),
                patch.object(sys, "argv", ["generate.py"]),
                redirect_stdout(stdout),
            ):
                status = GEN.main()
            self.assertEqual(status, 0)
            self.assertEqual(table.read_bytes(), GEN.render())
            self.assertIn("wrote 256 rows", stdout.getvalue())

    def test_real_check_entrypoint_rejects_missing_file(self) -> None:
        with tempfile.TemporaryDirectory(prefix="board-vm-fixture-check-") as temp_name:
            table = Path(temp_name) / "missing.tfv"
            status, stdout, stderr = self.run_check(table)
        self.assertEqual(status, 1)
        self.assertEqual(stdout, "")
        self.assertIn("cannot read pinned fixture", stderr)

    def test_real_check_entrypoint_rejects_truncated_duplicate_and_corrupt_rows(self) -> None:
        expected = GEN.render()
        lines = expected.splitlines(keepends=True)
        self.assertEqual(len(lines), 258)  # header, comment, 256 domain rows
        variants = {
            "truncated": b"".join(lines[:-1]),
            "duplicate": b"".join([*lines[:-1], lines[2]]),
            "corrupt": expected.replace(b"Kcrc I", b"Kcrc I9", 1),
        }
        for case, damaged in variants.items():
            with self.subTest(case=case), tempfile.TemporaryDirectory(prefix="board-vm-fixture-check-") as temp_name:
                table = Path(temp_name) / "crc16-singletons.tfv"
                table.write_bytes(damaged)
                status, stdout, stderr = self.run_check(table)
            self.assertEqual(status, 1)
            self.assertEqual(stdout, "")
            self.assertIn("drifted from independent generator", stderr)

    def test_published_producer_guard_refuses_wrong_crc_parameters(self) -> None:
        with patch.object(GEN.binascii, "crc_hqx", return_value=0):
            with self.assertRaisesRegex(RuntimeError, "published check vector"):
                GEN.render()


if __name__ == "__main__":
    unittest.main()
