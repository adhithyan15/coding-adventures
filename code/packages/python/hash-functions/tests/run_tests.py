"""Unified TAP v14 test runner for ``hash-functions``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_analysis  # noqa: E402
import test_djb2  # noqa: E402
import test_fnv1a  # noqa: E402
import test_murmur3  # noqa: E402
import test_polynomial_rolling  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all hash-functions tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_analysis,
        test_djb2,
        test_fnv1a,
        test_murmur3,
        test_polynomial_rolling,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
