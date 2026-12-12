"""Combined TAP v14 test runner for cas-limit-series."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_limit  # noqa: E402
import test_phase20  # noqa: E402
import test_series_limit  # noqa: E402
import test_taylor  # noqa: E402
from _bootstrap_helpers import register_module  # noqa: E402
from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402


def build_suite() -> Suite:
    """Register all cas-limit-series tests on a deterministic TAP v14 Suite."""
    suite = Suite()
    for mod_name, module in (
        ("test_limit", test_limit),
        ("test_phase20", test_phase20),
        ("test_series_limit", test_series_limit),
        ("test_taylor", test_taylor),
    ):
        register_module(suite, mod_name, module)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
