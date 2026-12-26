"""Combined TAP v14 test runner for forme-plugin-runner-py."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_security import register_tests as register_security_tests  # noqa: E402
from test_stage import register_tests as register_stage_tests  # noqa: E402
from test_wire import register_tests as register_wire_tests  # noqa: E402


def main() -> int:
    """Execute all forme-plugin-runner-py test suites."""
    suite = Suite()
    register_stage_tests(suite)
    register_wire_tests(suite)
    register_security_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
