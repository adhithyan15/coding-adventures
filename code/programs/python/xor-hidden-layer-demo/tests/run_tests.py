"""Unified TAP v14 test runner for xor-hidden-layer-demo."""

from __future__ import annotations

from coding_adventures_test_bootstrap import Suite, run_main
from test_xor_demo import register_tests


def build_suite() -> Suite:
    """Collect all xor-hidden-layer-demo tests into one deterministic Suite."""
    suite = Suite()
    register_tests(suite)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
