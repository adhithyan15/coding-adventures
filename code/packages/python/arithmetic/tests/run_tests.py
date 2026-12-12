"""Combined TAP v14 test runner for arithmetic."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_adders import register_tests as register_adder_tests  # noqa: E402
from test_alu import register_tests as register_alu_tests  # noqa: E402


def main() -> int:
    suite = Suite()
    register_adder_tests(suite)
    register_alu_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
