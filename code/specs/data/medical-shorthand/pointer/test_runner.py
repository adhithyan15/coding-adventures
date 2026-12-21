"""Benign negative controls for execution budgets, not large Datalog programs."""
import sys
import unittest

import core
from .runner import Budget, capture


class RunnerTests(unittest.TestCase):
    def test_small_output_roundtrips(self):
        code, out, err = capture([sys.executable, "-c", "print('budget control')"], Budget())
        self.assertEqual((code, out, err), (0, b"budget control\n", b""))

    def test_large_benign_output_fails_closed(self):
        with self.assertRaisesRegex(core.Invalid, "output budget"):
            capture([sys.executable, "-c", "print('a' * 4096)"], Budget(output_bytes=1024))

    def test_wall_budget_stops_a_sleeping_child(self):
        with self.assertRaisesRegex(core.Invalid, "wall-time budget"):
            capture([sys.executable, "-c", "import time; time.sleep(10)"], Budget(wall_seconds=1))

    def test_actual_heap_and_mmap_enforcement_probe(self):
        from pathlib import Path
        worker = Path(__file__).with_name("limits.py")
        code, out, err = capture([sys.executable, str(worker), "--probe"], Budget(wall_seconds=5))
        self.assertEqual((code, out, err), (0, b"", b""))

    def test_invalid_budgets_never_start_a_child(self):
        for budget in (Budget(memory_mib=1), Budget(cpu_seconds=0), Budget(output_bytes=True), Budget(wall_seconds=9999)):
            with self.assertRaises(core.Invalid):
                capture(["not-started"], budget)


if __name__ == "__main__":
    unittest.main()
