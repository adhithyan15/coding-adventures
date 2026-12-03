"""Bounded fail-closed tests for the independent CRC TFV producer."""
from __future__ import annotations

import binascii
import hashlib
import importlib.util
import re
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
GEN_PATH = HERE / "generate.py"
SPEC_PATH = HERE.parents[1] / "board-vm-protocol.warrant"
SPEC = importlib.util.spec_from_file_location("board_vm_crc_fixture", GEN_PATH)
assert SPEC is not None and SPEC.loader is not None
GEN = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(GEN)


class FixtureTests(unittest.TestCase):
    def test_table_is_complete_unique_and_independently_recomputed(self) -> None:
        data = GEN.render()
        lines = data.decode("ascii").splitlines()[2:]
        self.assertEqual(len(lines), 256)
        values: dict[int, int] = {}
        names: set[str] = set()
        for line in lines:
            match = re.fullmatch(r"(byte-[0-9a-f]{2}) R2 Kdata X([0-9a-f]{2}) Kcrc I([0-9]+)", line)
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

    def test_missing_and_corrupt_rows_and_hash_drift_are_detectable(self) -> None:
        expected = GEN.render()
        rows = expected.splitlines(keepends=True)
        self.assertNotEqual(b"".join(rows[:-1]), expected)  # missing final domain row
        corrupted = expected.replace(b"Kcrc I", b"Kcrc I9", 1)
        self.assertNotEqual(corrupted, expected)
        expected_hash = hashlib.sha256(expected).hexdigest()
        warrant = SPEC_PATH.read_text(encoding="utf-8")
        pin = re.search(r'sha256 b"([0-9a-f]{64})"', warrant)
        self.assertIsNotNone(pin)
        assert pin is not None
        self.assertEqual(pin.group(1), expected_hash)
        self.assertNotEqual(hashlib.sha256(corrupted).hexdigest(), pin.group(1))
        self.assertNotEqual(hashlib.sha256(b"".join(rows[:-1])).hexdigest(), pin.group(1))

    def test_published_producer_guard(self) -> None:
        self.assertEqual(binascii.crc_hqx(b"123456789", 0xFFFF), 0x29B1)


if __name__ == "__main__":
    unittest.main()
