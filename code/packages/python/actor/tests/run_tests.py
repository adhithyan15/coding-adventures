"""Unified TAP v14 test runner for coding-adventures-actor."""

from __future__ import annotations

from coding_adventures_test_bootstrap import Suite, run_main
from test_actor import register_tests as register_actor
from test_actor_system import register_tests as register_actor_system
from test_channel import register_tests as register_channel
from test_message import register_tests as register_message


def build_suite() -> Suite:
    """Collect all actor test modules into a single deterministic Suite."""
    suite = Suite()
    register_actor(suite)
    register_actor_system(suite)
    register_channel(suite)
    register_message(suite)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
