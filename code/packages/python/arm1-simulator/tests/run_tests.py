"""Combined TAP v14 test runner for arm1-simulator."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_arm1_simulator import (  # noqa: E402
    register_tests as register_arm1_simulator_tests,
)
from test_simulator_protocol_conformance import (  # noqa: E402
    register_tests as register_protocol_tests,
)


def main() -> int:
    """Execute all arm1-simulator test suites."""
    suite = Suite()
    register_arm1_simulator_tests(suite)
    register_protocol_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
