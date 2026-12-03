"""Checks the independent Board VM IR TFV fixture producer."""
from __future__ import annotations

import hashlib
import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("generate.py")
SPEC = importlib.util.spec_from_file_location("board_vm_ir_fixture_generator", SCRIPT)
assert SPEC is not None and SPEC.loader is not None
GENERATOR = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(GENERATOR)


class FixtureGeneratorTests(unittest.TestCase):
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


if __name__ == "__main__":
    unittest.main()
