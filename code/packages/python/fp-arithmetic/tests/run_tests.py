"""Unified TAP v14 test runner for ``fp-arithmetic``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_fma  # noqa: E402
import test_formats  # noqa: E402
import test_fp_adder  # noqa: E402
import test_fp_multiplier  # noqa: E402
import test_gates  # noqa: E402
import test_ieee754  # noqa: E402
import test_pipeline  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all fp-arithmetic tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_fma,
        test_formats,
        test_fp_adder,
        test_fp_multiplier,
        test_gates,
        test_ieee754,
        test_pipeline,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
