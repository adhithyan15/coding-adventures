"""IR wrapper delegates to the established fresh-output gate with exact paths."""
from __future__ import annotations
import contextlib, importlib.util, io, unittest
from pathlib import Path
import subprocess
import tempfile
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
        self.assertIn("match committed HEAD bytes", output.getvalue())
        self.assertIn("byte-for-byte", output.getvalue())

    def test_head_parity_refuses_changed_or_missing_generated_bytes(self):
        relative = "code/packages/rust/board-vm-ir/tests/generated/warrant_evidence.rs"
        with tempfile.TemporaryDirectory(prefix="board-vm-ir-head-parity-") as temporary:
            repo = Path(temporary)
            tracked = repo / relative
            tracked.parent.mkdir(parents=True)
            tracked.write_bytes(b"generated harness bytes\n")
            subprocess.run(["git", "init", "-q", str(repo)], check=True)
            subprocess.run(["git", "-C", str(repo), "add", relative], check=True)
            subprocess.run(
                ["git", "-C", str(repo), "-c", "user.name=IR tests", "-c", "user.email=ir-tests@example.invalid", "commit", "-qm", "baseline"],
                check=True,
            )

            self.assertEqual(GATE.head_byte_parity(repo, (relative,)), (True, "fixture and generated evidence inputs match committed HEAD bytes"))
            tracked.write_bytes(b"stale generated harness bytes\n")
            ok, detail = GATE.head_byte_parity(repo, (relative,))
            self.assertFalse(ok)
            self.assertIn("differs from committed HEAD bytes", detail)
            tracked.unlink()
            ok, detail = GATE.head_byte_parity(repo, (relative,))
            self.assertFalse(ok)
            self.assertIn("missing or not a regular file", detail)
if __name__ == "__main__": unittest.main()
