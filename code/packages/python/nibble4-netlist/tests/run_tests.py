"""Unified TAP v14 test runner for ``nibble4-netlist``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_alu  # noqa: E402
import test_builder  # noqa: E402
import test_decoder  # noqa: E402
import test_pc  # noqa: E402
import test_regfile  # noqa: E402
import test_registers  # noqa: E402
import test_stack  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all nibble4-netlist tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_alu,
        test_builder,
        test_decoder,
        test_pc,
        test_regfile,
        test_registers,
        test_stack,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
