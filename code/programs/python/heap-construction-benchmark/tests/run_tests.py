"""Unified TAP v14 test runner for heap-construction-benchmark."""

from __future__ import annotations

import test_driver
from _harness import register_module
from coding_adventures_test_bootstrap import Suite, run_main


def build_suite() -> Suite:
    """Collect all heap-construction-benchmark tests into one Suite."""
    suite = Suite()
    register_module(suite, test_driver)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
