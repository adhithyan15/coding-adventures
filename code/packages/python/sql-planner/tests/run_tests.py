"""Unified TAP v14 test runner for ``sql-planner``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_errors  # noqa: E402
import test_expr  # noqa: E402
import test_plan  # noqa: E402
import test_planner_aggregate  # noqa: E402
import test_planner_correlated  # noqa: E402
import test_planner_ddl  # noqa: E402
import test_planner_derived_table  # noqa: E402
import test_planner_dml  # noqa: E402
import test_planner_join  # noqa: E402
import test_planner_resolution  # noqa: E402
import test_planner_returning  # noqa: E402
import test_planner_select  # noqa: E402
import test_planner_window  # noqa: E402
import test_schema_provider  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all sql-planner tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_errors,
        test_expr,
        test_plan,
        test_planner_aggregate,
        test_planner_correlated,
        test_planner_ddl,
        test_planner_derived_table,
        test_planner_dml,
        test_planner_join,
        test_planner_resolution,
        test_planner_returning,
        test_planner_select,
        test_planner_window,
        test_schema_provider,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
