"""Unified TAP v14 test runner for ``process-manager``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_pcb  # noqa: E402
import test_priority_scheduler  # noqa: E402
import test_process_manager  # noqa: E402
import test_signals  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all process-manager tests into one deterministic ``Suite``."""
    suite = Suite()
    for mod in (
        test_pcb,
        test_priority_scheduler,
        test_process_manager,
        test_signals,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
