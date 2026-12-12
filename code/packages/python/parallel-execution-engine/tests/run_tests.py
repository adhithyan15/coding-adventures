"""Unified TAP v14 test runner for ``parallel-execution-engine``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_cross_engine  # noqa: E402
import test_mac_array_engine  # noqa: E402
import test_protocols  # noqa: E402
import test_subslice_engine  # noqa: E402
import test_systolic_array  # noqa: E402
import test_warp_engine  # noqa: E402
import test_wavefront_engine  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all parallel-execution-engine tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_cross_engine,
        test_mac_array_engine,
        test_protocols,
        test_subslice_engine,
        test_systolic_array,
        test_warp_engine,
        test_wavefront_engine,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
