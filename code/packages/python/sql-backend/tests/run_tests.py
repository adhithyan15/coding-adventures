"""Unified TAP v14 test runner for ``sql-backend``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_backend_adapter  # noqa: E402
import test_conformance  # noqa: E402
import test_errors  # noqa: E402
import test_in_memory  # noqa: E402
import test_index_interface  # noqa: E402
import test_row  # noqa: E402
import test_schema  # noqa: E402
import test_sqlite_master  # noqa: E402
import test_sqlite_sequence  # noqa: E402
import test_strict_tables  # noqa: E402
import test_values  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all sql-backend tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_backend_adapter,
        test_conformance,
        test_errors,
        test_in_memory,
        test_index_interface,
        test_row,
        test_schema,
        test_sqlite_master,
        test_sqlite_sequence,
        test_strict_tables,
        test_values,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
