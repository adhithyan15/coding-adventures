import importlib.util
from pathlib import Path
import sys
import unittest


SCRIPT = Path(__file__).resolve().parents[1] / "board_vm_client_reset_controls.py"
sys.path.insert(0, str(SCRIPT.parent))
SPEC = importlib.util.spec_from_file_location("board_vm_client_reset_controls", SCRIPT)
MODULE = importlib.util.module_from_spec(SPEC)
assert SPEC.loader is not None
SPEC.loader.exec_module(MODULE)


class ResetControlSourceTests(unittest.TestCase):
    def test_subject_anchors_are_unique_and_tested(self):
        source = (MODULE.RUST_SOURCE / "board-vm-client/src/lib.rs").read_bytes()
        self.assertEqual(source.count(b"if !payload.is_empty() {\n            return Err(ClientError::Protocol(ProtocolError::PayloadLengthMismatch));"), 1)
        self.assertEqual(source.count(b"return Err(ClientError::Board(error.into()));"), 1)
        self.assertIn(b"a nonempty RESET_VM ACK must be refused", source)
        self.assertIn(b"a correlated cleanup ERROR must remain a board error", source)


if __name__ == "__main__":
    unittest.main()
