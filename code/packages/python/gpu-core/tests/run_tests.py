"""Unified TAP v14 test runner for ``gpu-core``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_core  # noqa: E402
import test_generic_isa  # noqa: E402
import test_memory  # noqa: E402
import test_opcodes  # noqa: E402
import test_programs  # noqa: E402
import test_registers  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all gpu-core tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_core,
        test_generic_isa,
        test_memory,
        test_opcodes,
        test_programs,
        test_registers,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
