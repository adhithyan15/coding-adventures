"""Bounded capture conformance using short, deterministic subprocess fixtures."""

import subprocess
import sys
import unittest

from examples.bounded_cli import bounded_cli


class BoundedExecutorTests(unittest.TestCase):
    def test_exact_budget_preserves_stdout_and_discards_stderr(self):
        program = 'import sys\nsys.stderr.write("diagnostic")\nsys.stdout.buffer.write(b"proof")\n'
        self.assertEqual(bounded_cli(sys.executable, program, 5), b"proof")

    def test_output_beyond_budget_is_rejected(self):
        with self.assertRaisesRegex(ValueError, "byte budget"):
            bounded_cli(sys.executable, 'print("proof")', 5)

    def test_timeout_and_failed_exit_reach_the_caller(self):
        with self.assertRaises(TimeoutError):
            bounded_cli(sys.executable, "import time; time.sleep(1)", 10, timeout=0.01)
        with self.assertRaises(subprocess.CalledProcessError):
            bounded_cli(sys.executable, "raise SystemExit(7)", 10)
