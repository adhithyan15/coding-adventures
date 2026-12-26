"""Combined TAP v14 test runner for intel4004-backend."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_backend import register_tests as register_backend_tests  # noqa: E402
from test_codegen import register_tests as register_codegen_tests  # noqa: E402


def main() -> int:
    """Execute all intel4004-backend test suites."""
    suite = Suite()
    register_backend_tests(suite)
    register_codegen_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
