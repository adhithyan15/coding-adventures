"""Combined TAP v14 test runner for cli-assembly-writer."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_real_dotnet import register_tests as register_real_dotnet_tests  # noqa: E402
from test_writer import register_tests as register_writer_tests  # noqa: E402


def main() -> int:
    """Execute all cli-assembly-writer test suites."""
    suite = Suite()
    register_writer_tests(suite)
    register_real_dotnet_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
