"""Fail-closed unit checks for the CRC semantic-mutation helper."""
from __future__ import annotations

import importlib.util
import unittest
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
        self.assertTrue(MUTANT.semantic_problems(1, "\n".join(points), ""))  # missing plan
        self.assertTrue(MUTANT.semantic_problems(1, "1..7\n" + "\n".join(points), ""))  # truncated plan
        self.assertTrue(MUTANT.semantic_problems(1, "1..1\nBail out!\n", ""))
        self.assertTrue(MUTANT.semantic_problems(101, "", "error: failed to compile"))
        # A table point in stdout does not let an example failure in stderr pass.
        self.assertTrue(MUTANT.semantic_problems(1, "1..1\nnot ok 1 - " + MUTANT.EXPECTED_TABLE + "\n", "not ok 5 - " + MUTANT.EXPECTED_EXAMPLE))
        wrong = complete.replace(MUTANT.EXPECTED_TABLE, MUTANT.EXPECTED_TABLE + "-wrong")
        self.assertTrue(MUTANT.semantic_problems(1, wrong, ""))

    def test_changed_source_hash_is_well_formed_and_required(self) -> None:
        baseline = "a" * 64
        mutant = "b" * 64
        self.assertTrue(MUTANT.distinct_source_hash(mutant, baseline))
        self.assertFalse(MUTANT.distinct_source_hash(baseline, baseline))
        self.assertFalse(MUTANT.distinct_source_hash("mutant-sha", baseline))
        self.assertFalse(MUTANT.distinct_source_hash("g" * 64, baseline))
        self.assertFalse(MUTANT.distinct_source_hash(None, baseline))
        self.assertFalse(MUTANT.distinct_source_hash(mutant, "short"))

    def test_command_uses_argument_vector_and_manifest_path(self) -> None:
        manifest = Path(r"C:\temp\board-vm\Cargo.toml")
        self.assertEqual(MUTANT.cargo_argv(manifest), [
            "cargo", "test", "--offline", "--manifest-path", str(manifest),
            "--test", "warrant_evidence", "--", "--nocapture",
        ])


if __name__ == "__main__":
    unittest.main()
