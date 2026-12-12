"""Unified TAP v14 test runner for ``interpreter-ir``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_heap_opcodes  # noqa: E402
import test_instr_observation  # noqa: E402
import test_interpreter_ir  # noqa: E402
import test_slot_state  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all interpreter-ir tests into one deterministic Suite."""
    suite = Suite()
    register_module(suite, test_heap_opcodes)
    register_module(suite, test_instr_observation)
    register_module(suite, test_interpreter_ir)
    register_module(suite, test_slot_state)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
