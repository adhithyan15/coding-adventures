"""Unified TAP v14 test runner for ``sql-optimizer``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_constant_folding  # noqa: E402
import test_coverage_extras  # noqa: E402
import test_dead_code  # noqa: E402
import test_driver  # noqa: E402
import test_limit_pushdown  # noqa: E402
import test_predicate_pushdown  # noqa: E402
import test_projection_pruning  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all sql-optimizer tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_constant_folding,
        test_coverage_extras,
        test_dead_code,
        test_driver,
        test_limit_pushdown,
        test_predicate_pushdown,
        test_projection_pruning,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
