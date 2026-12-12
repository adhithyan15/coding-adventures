"""Unified TAP v14 test runner for coding-adventures-aarch64-simulator."""

from __future__ import annotations

from coding_adventures_test_bootstrap import Suite, run_main
from test_coverage import register_tests as register_coverage
from test_instructions import register_tests as register_instructions
from test_programs import register_tests as register_programs
from test_protocol import register_tests as register_protocol


def build_suite() -> Suite:
    """Collect all aarch64-simulator test modules into one deterministic Suite."""
    suite = Suite()
    register_protocol(suite)
    register_instructions(suite)
    register_coverage(suite)
    register_programs(suite)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
