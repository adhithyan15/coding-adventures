"""Unified TAP v14 test runner for coding-adventures-beam-bytecode-encoder."""

from __future__ import annotations

from coding_adventures_test_bootstrap import Suite, run_main
from test_compact_term import register_tests as register_compact_term
from test_encode_module import register_tests as register_encode_module
from test_real_erl import register_tests as register_real_erl
from test_round_trip import register_tests as register_round_trip


def build_suite() -> Suite:
    """Collect all beam-bytecode-encoder tests into a single deterministic Suite."""
    suite = Suite()
    register_compact_term(suite)
    register_encode_module(suite)
    register_round_trip(suite)
    register_real_erl(suite)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
