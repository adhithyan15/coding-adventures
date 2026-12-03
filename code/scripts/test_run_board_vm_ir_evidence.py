"""IR wrapper delegates to the established fresh-output gate with exact paths."""
from __future__ import annotations
import contextlib, importlib.util, io, unittest
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from unittest.mock import patch
SCRIPT = Path(__file__).with_name("run_board_vm_ir_evidence.py")
SPEC = importlib.util.spec_from_file_location("ir_evidence_gate", SCRIPT)
assert SPEC and SPEC.loader
GATE = importlib.util.module_from_spec(SPEC); SPEC.loader.exec_module(GATE)
class IREvidenceTests(unittest.TestCase):
    def test_constants_and_real_exact_head_run(self):
        self.assertEqual(GATE.MANIFEST_REL, "code/packages/rust/board-vm-ir/evidence/test-manifest.json")
        self.assertEqual(GATE.PACKAGE, "board-vm-ir")
        command = [sys.executable]
        coverage_config = os.environ.get("BVM_IR_COVERAGE_RC")
        if coverage_config:
            command.extend(["-m", "coverage", "run", "--rcfile", coverage_config, "--parallel-mode"])
        command.append(str(SCRIPT))
        result = subprocess.run(command, check=False, capture_output=True, text=True, timeout=300)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("match committed HEAD bytes", result.stdout)
        self.assertIn("byte-for-byte", result.stdout)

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
            self.assertFalse(GATE.head_byte_parity(repo, ("uncommitted/missing-output",))[0])

            outside = repo / "outside"
            outside.write_bytes(b"generated harness bytes\n")
            tracked.symlink_to(outside)
            ok, detail = GATE.head_byte_parity(repo, (relative,))
            self.assertFalse(ok)
            self.assertIn("missing or not a regular file", detail)

            tracked.unlink()
            tracked.write_bytes(b"generated harness bytes\n")
            original_read_bytes = Path.read_bytes
            def fail_tracked_read(path):
                if path == tracked:
                    raise OSError("simulated concurrent removal")
                return original_read_bytes(path)
            with patch.object(Path, "read_bytes", fail_tracked_read):
                ok, detail = GATE.head_byte_parity(repo, (relative,))
            self.assertFalse(ok)
            self.assertIn("cannot read generated evidence input", detail)

    def test_main_aborts_on_bounded_generator_refusal_before_manifest_run(self):
        failures = [
            ((1, "", "generator failed", None, False), "exited 1"),
            ((-1, "", "", "cargo unavailable", False), "could not launch"),
            ((-9, "", "", None, True), "timed out"),
        ]
        for result, expected in failures:
            with self.subTest(expected=expected):
                with patch.object(GATE, "run_command", return_value=result), patch.object(GATE, "fresh_manifest_run") as fresh:
                    with contextlib.redirect_stderr(io.StringIO()) as error_output:
                        self.assertEqual(GATE.main(), 1)
                self.assertIn(expected, error_output.getvalue())
                fresh.assert_not_called()

    def test_main_rejects_a_failed_second_generator_and_a_stale_manifest(self):
        successful_check = (0, "", "", None, False)
        failed_check = (1, "stale output", "", None, False)
        with patch.object(GATE, "run_command", side_effect=[successful_check, failed_check]), patch.object(GATE, "fresh_manifest_run") as fresh:
            with contextlib.redirect_stderr(io.StringIO()) as error_output:
                self.assertEqual(GATE.main(), 1)
        self.assertIn("Warrant evidence generator exited 1", error_output.getvalue())
        fresh.assert_not_called()

        with patch.object(GATE, "check_generated_inputs", return_value=(True, "inputs match")), patch.object(
            GATE, "committed_baseline", return_value=(None, "committed manifest missing")
        ), patch.object(GATE, "fresh_manifest_run") as fresh:
            with contextlib.redirect_stderr(io.StringIO()) as error_output:
                self.assertEqual(GATE.main(), 1)
        self.assertIn("committed manifest missing", error_output.getvalue())
        fresh.assert_not_called()

    def test_main_rejects_a_nonmatching_fresh_manifest(self):
        with patch.object(GATE, "check_generated_inputs", return_value=(True, "inputs match")), patch.object(
            GATE, "committed_baseline", return_value=(b"baseline", "")
        ), patch.object(GATE, "fresh_manifest_run", return_value=(False, "fresh bytes differ")):
            with contextlib.redirect_stderr(io.StringIO()) as error_output:
                self.assertEqual(GATE.main(), 1)
        self.assertIn("fresh bytes differ", error_output.getvalue())
if __name__ == "__main__": unittest.main()
