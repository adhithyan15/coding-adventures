"""Combined TAP v14 test runner for commonmark-parser."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_commonmark_spec import (  # noqa: E402
    register_tests as register_commonmark_spec_tests,
)
from test_parse import register_tests as register_parse_tests  # noqa: E402


def main() -> int:
    """Execute all commonmark-parser test suites."""
    suite = Suite()
    register_parse_tests(suite)
    register_commonmark_spec_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
