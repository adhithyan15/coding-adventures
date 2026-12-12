"""Unified TAP v14 test runner for ``hdl-ir``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_expr  # noqa: E402
import test_hir  # noqa: E402
import test_stmt  # noqa: E402
import test_types  # noqa: E402
import test_validate  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all hdl-ir tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_expr,
        test_hir,
        test_stmt,
        test_types,
        test_validate,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
