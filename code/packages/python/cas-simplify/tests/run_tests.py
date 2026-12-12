"""Combined TAP v14 test runner for cas-simplify."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_assumptions_compound import (  # noqa: E402
    register_tests as register_assumptions_compound_tests,
)
from test_canonical import register_tests as register_canonical_tests  # noqa: E402
from test_numeric_fold import (  # noqa: E402
    register_tests as register_numeric_fold_tests,
)
from test_phase21 import register_tests as register_phase21_tests  # noqa: E402
from test_simplify import register_tests as register_simplify_tests  # noqa: E402


def main() -> int:
    """Execute all cas-simplify test suites."""
    suite = Suite()
    register_assumptions_compound_tests(suite)
    register_canonical_tests(suite)
    register_numeric_fold_tests(suite)
    register_phase21_tests(suite)
    register_simplify_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
