"""Unified TAP v14 test runner for coding-adventures-aarch64-gatelevel."""

from __future__ import annotations

from coding_adventures_test_bootstrap import Suite, run_main
from test_alu import register_tests as register_alu
from test_bits import register_tests as register_bits
from test_decoder import register_tests as register_decoder
from test_equivalence import register_tests as register_equivalence
from test_programs import register_tests as register_programs
from test_register_file import register_tests as register_register_file


def build_suite() -> Suite:
    """Collect all aarch64-gatelevel test modules into one deterministic Suite."""
    suite = Suite()
    register_bits(suite)
    register_alu(suite)
    register_register_file(suite)
    register_decoder(suite)
    register_programs(suite)
    register_equivalence(suite)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
