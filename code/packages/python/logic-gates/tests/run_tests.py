"""Unified TAP v14 test runner for ``logic-gates``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_combinational  # noqa: E402
import test_gates  # noqa: E402
import test_gates_exhaustive  # noqa: E402
import test_hardening  # noqa: E402
import test_hardening_meta  # noqa: E402
import test_mux_snapshot  # noqa: E402
import test_sequential  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all logic-gates tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_combinational,
        test_gates,
        test_gates_exhaustive,
        test_hardening,
        test_hardening_meta,
        test_mux_snapshot,
        test_sequential,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
