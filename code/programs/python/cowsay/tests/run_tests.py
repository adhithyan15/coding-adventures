"""Unified TAP v14 test runner for cowsay."""

from __future__ import annotations

import test_cow_path
from _harness import register_module
from coding_adventures_test_bootstrap import Suite, run_main


def build_suite() -> Suite:
    """Collect all cowsay tests into one deterministic Suite."""
    suite = Suite()
    register_module(suite, test_cow_path)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
