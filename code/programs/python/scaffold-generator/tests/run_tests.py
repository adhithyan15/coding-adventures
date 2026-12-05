"""Unified TAP v14 test runner for scaffold-generator."""

from __future__ import annotations

import test_scaffold_generator
from _harness import register_module
from coding_adventures_test_bootstrap import Suite, run_main


def build_suite() -> Suite:
    """Collect all scaffold-generator tests into one deterministic Suite."""
    suite = Suite()
    register_module(suite, test_scaffold_generator)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
