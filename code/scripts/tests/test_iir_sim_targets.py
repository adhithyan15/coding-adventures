"""Tests for code/scripts/iir_sim_targets.py, including its negative controls.

Each control plants one defect in a copy of the committed table, or in a tiny
temporary tree, and requires the checker to report it.

Run from the repository root::

    python3 -m unittest discover -s code/scripts/tests -p 'test_iir_sim_targets.py'
"""

from __future__ import annotations

import copy
import json
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "code" / "scripts"))

import iir_sim_targets as checker

TABLE = json.loads((ROOT / checker.TABLE).read_text("utf-8"))


class CommittedTable(unittest.TestCase):
    def test_committed_table_passes(self):
        self.assertEqual(checker.check(ROOT, TABLE), [])

    def assert_reports(self, table: dict, text: str):
        problems = checker.check(ROOT, table)
        self.assertTrue(any(text in p for p in problems), problems)

    def mutate(self, row_id: str, **changes) -> dict:
        table = copy.deepcopy(TABLE)
        next(r for r in table["targets"] if r["id"] == row_id).update(changes)
        return table

    def test_a_missing_row_fails(self):
        table = copy.deepcopy(TABLE)
        table["targets"] = [r for r in table["targets"] if r["id"] != "intel8008"]
        self.assert_reports(table, "intel8008-backend: emits machine code")

    def test_a_missing_abi_row_fails(self):
        table = copy.deepcopy(TABLE)
        table["targets"] = [r for r in table["targets"] if r["id"] != "x86_64-sysv"]
        self.assert_reports(table, "x86_64-sysv: x86_64-backend needs a row")

    def test_a_missing_test_path_fails(self):
        planted = "code/packages/rust/z80-backend/tests/no_such_test.rs"
        self.assert_reports(
            self.mutate("z80", execution_test=planted), "does not exist"
        )

    def test_a_test_that_runs_no_simulator_fails(self):
        # Byte pins only: it never names the simulator.
        planted = "code/packages/rust/ibm704-backend/tests/test_backend.rs"
        self.assert_reports(
            self.mutate("ibm704", execution_test=planted),
            "does not use ibm704_simulator",
        )

    def test_verified_without_a_test_fails(self):
        self.assert_reports(
            self.mutate("z80", execution_test=None),
            "verified without an execution_test",
        )

    def test_a_new_gap_fails(self):
        self.assert_reports(
            self.mutate("z80", status="gap", execution_test=None), "may only shrink"
        )

    def test_a_closed_gap_must_leave_the_baseline(self):
        table = copy.deepcopy(TABLE)
        table["gap_baseline"].append("z80")
        self.assert_reports(table, "no longer a gap")


class PlantedTree(unittest.TestCase):
    """A minimal repository, to control what the test file contains."""

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.write(
            "toy-backend/Cargo.toml",
            '[package]\nname = "toy-backend"\n[dependencies]\n'
            'jit-core = { path = "../jit-core" }\n'
            '[dev-dependencies]\ntoy-simulator = { path = "../toy-simulator" }\n',
        )
        self.write("toy-simulator/Cargo.toml", '[package]\nname = "toy-simulator"\n')
        self.table = {
            "schema_version": 1,
            "gap_baseline": [],
            "targets": [
                {
                    "id": "toy",
                    "backend": "toy-backend",
                    "simulator": "toy-simulator",
                    "execution_test": "code/packages/rust/toy-backend/tests/run.rs",
                    "independent_check": "none",
                    "independent_check_evidence": None,
                    "status": "verified",
                    "reason": "toy",
                }
            ],
        }

    def write(self, relative: str, text: str):
        path = self.root / checker.CRATES / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, "utf-8")

    def problems(self, source: str) -> list[str]:
        self.write("toy-backend/tests/run.rs", source)
        return checker.check(self.root, self.table)

    def test_a_running_test_passes(self):
        source = (
            "use toy_backend::compile;\nuse toy_simulator::Sim;\n"
            "#[test]\nfn t() { Sim::new().run(&compile()); }\n"
        )
        self.assertEqual(self.problems(source), [])

    def test_a_simulator_named_only_in_a_comment_fails(self):
        source = (
            "use toy_backend::compile;\n// toy_simulator::Sim would run(it)\n"
            "#[test]\nfn t() { compile(); }\n"
        )
        found = "\n".join(self.problems(source))
        self.assertIn("does not use toy_simulator", found)
        self.assertIn("never runs", found)

    def test_listed_tests(self):
        self.assertEqual(
            checker.test_targets(self.root, self.table), [("toy-backend", "run")]
        )


if __name__ == "__main__":
    unittest.main()
