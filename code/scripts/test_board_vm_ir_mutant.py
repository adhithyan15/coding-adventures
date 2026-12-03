"""Bounded regression tests for the real IR mutation controls."""
from __future__ import annotations
import importlib.util
import unittest
from pathlib import Path
SCRIPT = Path(__file__).with_name("check_board_vm_ir_mutant.py")
SPEC = importlib.util.spec_from_file_location("ir_mutant_gate", SCRIPT)
assert SPEC and SPEC.loader
GATE = importlib.util.module_from_spec(SPEC); SPEC.loader.exec_module(GATE)
class IRMutantTests(unittest.TestCase):
    def test_source_mutators_require_single_real_anchors(self):
        source = "pub fn called_capability(op: Op) -> Option<u16> { match op {\n        Op::CallU16(id) => Some(id),\n        _ => None,\n    } }"
        self.assertIn("Some(id as u8 as u16)", GATE.mutate_wide(source))
        self.assertIn("Op::Halt => Some(0)", GATE.mutate_halt(source))
        for mutate in (GATE.mutate_wide, GATE.mutate_halt):
            with self.assertRaises(ValueError): mutate("no production anchor")
    def test_strict_tap_requires_complete_named_point_and_rejects_signal(self):
        complete = "1..2\nnot ok 1 - warrant/board_vm_ir/example/wide_call\nnot ok 2 - warrant/board_vm_ir/table/call_u16\n"
        self.assertEqual(GATE.semantic_problems(101, complete, "", GATE.WIDE_ID, GATE.CALL_U16_ID), [])
        partial = "1..2\nnot ok 1 - warrant/board_vm_ir/example/wide_call\n"
        self.assertTrue(GATE.semantic_problems(101, partial, "", GATE.WIDE_ID, GATE.CALL_U16_ID))
        self.assertTrue(GATE.semantic_problems(-11, complete, "", GATE.WIDE_ID, GATE.CALL_U16_ID))
    def test_call_u16_receipt_rejects_changed_pin_and_failed_row_count(self):
        receipt = {
            "verdict": "fail", "cases": 65536, "rows_pinned": 65536,
            "table_sha256": GATE.APPROVED_U16_TABLE_SHA256, "failed_rows": 65280,
        }
        self.assertEqual(GATE.call_u16_table_problems(receipt), [])
        for field, value in (("table_sha256", "0" * 64), ("rows_pinned", 65535), ("failed_rows", 65279)):
            with self.subTest(field=field):
                mutated = dict(receipt, **{field: value})
                self.assertTrue(GATE.call_u16_table_problems(mutated))
    def test_both_real_mutants_are_detected(self):
        root = Path(__file__).resolve().parents[1]
        ok, detail = GATE.run_all(root / "packages/rust/board-vm-ir")
        self.assertTrue(ok, detail)
        self.assertIn("call_u16", detail)
        self.assertIn("none_halt", detail)
if __name__ == "__main__": unittest.main()
