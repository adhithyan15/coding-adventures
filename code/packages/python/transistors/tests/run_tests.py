"""Unified TAP v14 test runner for ``transistors``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_amplifier  # noqa: E402
import test_analysis  # noqa: E402
import test_bjt  # noqa: E402
import test_cmos_gates  # noqa: E402
import test_mosfet  # noqa: E402
import test_ttl_gates  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all transistors tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_amplifier,
        test_analysis,
        test_bjt,
        test_cmos_gates,
        test_mosfet,
        test_ttl_gates,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
