"""Unified TAP v14 test runner for grammar-tools."""

from __future__ import annotations

import test_cli
from _harness import register_module
from coding_adventures_test_bootstrap import Suite, run_main


def build_suite() -> Suite:
    """Collect all grammar-tools CLI tests into one deterministic Suite."""
    suite = Suite()
    register_module(suite, test_cli)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
