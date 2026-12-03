"""IR wrapper delegates to the established fresh-output gate with exact paths."""
from __future__ import annotations
import contextlib, importlib.util, io, unittest
from pathlib import Path
SCRIPT = Path(__file__).with_name("run_board_vm_ir_evidence.py")
SPEC = importlib.util.spec_from_file_location("ir_evidence_gate", SCRIPT)
assert SPEC and SPEC.loader
GATE = importlib.util.module_from_spec(SPEC); SPEC.loader.exec_module(GATE)
class IREvidenceTests(unittest.TestCase):
    def test_constants_and_real_exact_head_run(self):
        self.assertEqual(GATE.MANIFEST_REL, "code/packages/rust/board-vm-ir/evidence/test-manifest.json")
        self.assertEqual(GATE.PACKAGE, "board-vm-ir")
        with contextlib.redirect_stdout(io.StringIO()) as output:
            self.assertEqual(GATE.main(), 0)
        self.assertIn("byte-for-byte", output.getvalue())
if __name__ == "__main__": unittest.main()
