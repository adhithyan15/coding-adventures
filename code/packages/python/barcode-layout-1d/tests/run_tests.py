"""Unified TAP v14 test runner for coding-adventures-barcode-layout-1d."""

from __future__ import annotations

from coding_adventures_test_bootstrap import Suite, run_main
from test_barcode_layout_1d import register_tests as register_unit
from test_conformance import register_tests as register_conformance


def build_suite() -> Suite:
    """Collect all barcode-layout-1d tests into a single deterministic Suite."""
    suite = Suite()
    register_unit(suite)
    register_conformance(suite)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
