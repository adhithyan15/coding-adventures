"""Combined TAP v14 test runner for cas-substitution."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_replace_all import register_tests as register_replace_all_tests  # noqa: E402
from test_subst import register_tests as register_subst_tests  # noqa: E402


def main() -> int:
    """Execute all cas-substitution test suites."""
    suite = Suite()
    register_replace_all_tests(suite)
    register_subst_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
