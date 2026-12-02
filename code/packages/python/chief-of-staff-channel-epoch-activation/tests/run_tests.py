"""Combined TAP v14 test runner for chief-of-staff-channel-epoch-activation."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_d18t_fixtures import register_tests as register_d18t_tests  # noqa: E402
from test_invariant_three_and_custody_ordering import (  # noqa: E402
    register_tests as register_invariant_tests,
)
from test_orchestration import (  # noqa: E402
    register_tests as register_orchestration_tests,
)


def main() -> int:
    """Execute all chief-of-staff-channel-epoch-activation test suites."""
    suite = Suite()
    register_d18t_tests(suite)
    register_invariant_tests(suite)
    register_orchestration_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
