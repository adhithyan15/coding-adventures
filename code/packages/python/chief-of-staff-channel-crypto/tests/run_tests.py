"""Combined TAP v14 test runner for chief-of-staff-channel-crypto."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_d18f_fixtures import register_tests as register_d18f_tests  # noqa: E402
from test_d18q_fixtures import register_tests as register_d18q_tests  # noqa: E402


def main() -> int:
    """Execute all chief-of-staff-channel-crypto test suites."""
    suite = Suite()
    register_d18f_tests(suite)
    register_d18q_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
