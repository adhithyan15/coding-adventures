"""Combined TAP v14 test runner for cas-ode."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_frobenius import register_tests as register_frobenius_tests  # noqa: E402
from test_lie_symmetry import (
    register_tests as register_lie_symmetry_tests,  # noqa: E402
)
from test_ode import register_tests as register_ode_tests  # noqa: E402
from test_phase18 import register_tests as register_phase18_tests  # noqa: E402
from test_phase21 import register_tests as register_phase21_tests  # noqa: E402


def main() -> int:
    """Execute all cas-ode test suites."""
    suite = Suite()
    register_frobenius_tests(suite)
    register_lie_symmetry_tests(suite)
    register_ode_tests(suite)
    register_phase18_tests(suite)
    register_phase21_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
