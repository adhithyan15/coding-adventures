"""Unified TAP v14 test runner for ``virtual-dac``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_hostile_inputs  # noqa: E402
import test_pbt  # noqa: E402
import test_virtual_dac  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all virtual-dac tests into one deterministic ``Suite``."""
    suite = Suite()
    for mod in (test_virtual_dac, test_hostile_inputs, test_pbt):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
