"""Combined TAP v14 test runner for debug-sidecar."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main


def main() -> int:
    """Execute all debug-sidecar test suites."""
    tests_dir = str(Path(__file__).resolve().parent)
    if tests_dir not in sys.path:
        sys.path.insert(0, tests_dir)

    import test_reader
    import test_types
    import test_writer

    suite = Suite()
    test_reader.register_tests(suite)
    test_types.register_tests(suite)
    test_writer.register_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
