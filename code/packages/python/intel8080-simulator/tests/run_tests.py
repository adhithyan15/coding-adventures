"""Unified TAP v14 test runner for ``intel8080-simulator``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_arithmetic  # noqa: E402
import test_branch  # noqa: E402
import test_data_transfer  # noqa: E402
import test_flags  # noqa: E402
import test_io  # noqa: E402
import test_logical  # noqa: E402
import test_programs  # noqa: E402
import test_protocol  # noqa: E402
import test_stack  # noqa: E402
import test_state  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all intel8080-simulator tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_arithmetic,
        test_branch,
        test_data_transfer,
        test_flags,
        test_io,
        test_logical,
        test_programs,
        test_protocol,
        test_stack,
        test_state,
    ):
        register_module(suite, mod)
    test_arithmetic.register_parametrized(suite)
    test_data_transfer.register_parametrized(suite)
    test_flags.register_parametrized(suite)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
