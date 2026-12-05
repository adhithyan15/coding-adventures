"""Unified TAP v14 test runner for ``nib-compiler``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_codegen_regressions  # noqa: E402
import test_failclosed_regressions  # noqa: E402
import test_nib_compiler  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all nib-compiler tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_codegen_regressions,
        test_failclosed_regressions,
        test_nib_compiler,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
