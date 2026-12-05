"""Combined TAP v14 test runner for cas-matrix."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_arithmetic  # noqa: E402
import test_construction  # noqa: E402
import test_determinant  # noqa: E402
import test_phase19  # noqa: E402
import test_rowreduce  # noqa: E402
from _bootstrap_helpers import register_module  # noqa: E402
from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402


def build_suite() -> Suite:
    """Register all cas-matrix tests on a deterministic TAP v14 Suite."""
    suite = Suite()
    for mod_name, module in (
        ("test_arithmetic", test_arithmetic),
        ("test_construction", test_construction),
        ("test_determinant", test_determinant),
        ("test_phase19", test_phase19),
        ("test_rowreduce", test_rowreduce),
    ):
        register_module(suite, mod_name, module)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
