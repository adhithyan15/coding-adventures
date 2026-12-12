"""Unified TAP v14 test runner for ``bezier2d``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_bezier2d  # noqa: E402
import test_flattening_contract  # noqa: E402


def build_suite() -> Suite:
    """Collect all Bezier curve and flattening contract tests into one Suite."""
    suite = Suite()
    test_bezier2d.register(suite)
    test_flattening_contract.register(suite)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
