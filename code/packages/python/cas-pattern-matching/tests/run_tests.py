"""Combined TAP v14 test runner for cas-pattern-matching."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_apply_rule import register_tests as register_apply_rule_tests  # noqa: E402
from test_match_blank import register_tests as register_match_blank_tests  # noqa: E402
from test_match_literal import (  # noqa: E402
    register_tests as register_match_literal_tests,
)
from test_match_pattern import (  # noqa: E402
    register_tests as register_match_pattern_tests,
)
from test_phase22 import register_tests as register_phase22_tests  # noqa: E402
from test_rewrite import register_tests as register_rewrite_tests  # noqa: E402


def main() -> int:
    """Execute all cas-pattern-matching test suites."""
    suite = Suite()
    register_apply_rule_tests(suite)
    register_match_blank_tests(suite)
    register_match_literal_tests(suite)
    register_match_pattern_tests(suite)
    register_phase22_tests(suite)
    register_rewrite_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
