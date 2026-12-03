"""Unified TAP v14 test runner for ``sql-codegen``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_aggregate  # noqa: E402
import test_dml_ddl  # noqa: E402
import test_expressions  # noqa: E402
import test_program  # noqa: E402
import test_select  # noqa: E402
import test_window  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all sql-codegen tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_aggregate,
        test_dml_ddl,
        test_expressions,
        test_program,
        test_select,
        test_window,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
