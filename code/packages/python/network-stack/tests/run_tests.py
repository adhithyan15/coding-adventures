"""Unified TAP v14 test runner for ``network-stack``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_dns  # noqa: E402
import test_ethernet  # noqa: E402
import test_http  # noqa: E402
import test_ipv4  # noqa: E402
import test_network_simulation  # noqa: E402
import test_network_wire  # noqa: E402
import test_socket_api  # noqa: E402
import test_tcp  # noqa: E402
import test_udp  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all network-stack tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_dns,
        test_ethernet,
        test_http,
        test_ipv4,
        test_network_wire,
        test_network_simulation,
        test_socket_api,
        test_tcp,
        test_udp,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
