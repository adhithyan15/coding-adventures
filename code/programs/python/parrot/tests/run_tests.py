"""Unified TAP v14 test runner for parrot."""

from __future__ import annotations

import test_parrot
from _harness import register_module
from coding_adventures_test_bootstrap import Suite, run_main


def build_suite() -> Suite:
    """Collect all parrot tests into one deterministic Suite."""
    suite = Suite()
    register_module(suite, test_parrot)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
