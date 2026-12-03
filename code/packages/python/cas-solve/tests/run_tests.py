"""Combined TAP v14 test runner for cas-solve."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_cubic import register_tests as register_cubic_tests  # noqa: E402
from test_durand_kerner import (  # noqa: E402
    register_tests as register_durand_kerner_tests,
)
from test_inequality import register_tests as register_inequality_tests  # noqa: E402
from test_linear import register_tests as register_linear_tests  # noqa: E402
from test_linear_system import (  # noqa: E402
    register_tests as register_linear_system_tests,
)
from test_quadratic import register_tests as register_quadratic_tests  # noqa: E402
from test_quartic import register_tests as register_quartic_tests  # noqa: E402
from test_transcendental import (  # noqa: E402
    register_tests as register_transcendental_tests,
)


def main() -> int:
    """Execute all cas-solve test suites."""
    suite = Suite()
    register_cubic_tests(suite)
    register_durand_kerner_tests(suite)
    register_inequality_tests(suite)
    register_linear_tests(suite)
    register_linear_system_tests(suite)
    register_quadratic_tests(suite)
    register_quartic_tests(suite)
    register_transcendental_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
