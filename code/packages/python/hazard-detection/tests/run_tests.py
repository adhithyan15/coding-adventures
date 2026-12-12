"""Unified TAP v14 test runner for ``hazard-detection``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_control_hazard  # noqa: E402
import test_data_hazard  # noqa: E402
import test_hazard_unit  # noqa: E402
import test_structural_hazard  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all hazard-detection tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_control_hazard,
        test_data_hazard,
        test_hazard_unit,
        test_structural_hazard,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
