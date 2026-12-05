"""Unified TAP v14 test runner for ``compute-unit``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_amd_compute_unit  # noqa: E402
import test_cross_architecture  # noqa: E402
import test_matrix_multiply_unit  # noqa: E402
import test_neural_engine_core  # noqa: E402
import test_protocols  # noqa: E402
import test_streaming_multiprocessor  # noqa: E402
import test_xe_core  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all compute-unit tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_amd_compute_unit,
        test_cross_architecture,
        test_matrix_multiply_unit,
        test_neural_engine_core,
        test_protocols,
        test_streaming_multiprocessor,
        test_xe_core,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
