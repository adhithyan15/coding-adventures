"""Combined TAP v14 test runner for cas-trig."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_special_values import (  # noqa: E402
    register_tests as register_special_values_tests,
)
from test_trig_expand import register_tests as register_trig_expand_tests  # noqa: E402
from test_trig_reduce import register_tests as register_trig_reduce_tests  # noqa: E402
from test_trig_simplify import (  # noqa: E402
    register_tests as register_trig_simplify_tests,
)


def main() -> int:
    """Execute all cas-trig test suites."""
    suite = Suite()
    register_special_values_tests(suite)
    register_trig_expand_tests(suite)
    register_trig_reduce_tests(suite)
    register_trig_simplify_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
