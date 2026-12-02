"""Combined TAP v14 test runner for cpu-simulator."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_cpu import register_tests as register_cpu_tests  # noqa: E402
from test_memory import register_tests as register_memory_tests  # noqa: E402
from test_registers import register_tests as register_register_tests  # noqa: E402
from test_sparse_memory import (
    register_tests as register_sparse_memory_tests,  # noqa: E402
)


def main() -> int:
    """Execute all cpu-simulator test suites."""
    suite = Suite()
    register_cpu_tests(suite)
    register_memory_tests(suite)
    register_register_tests(suite)
    register_sparse_memory_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
