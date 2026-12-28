"""Unified TAP v14 test runner for ``grammar-tools``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_cli  # noqa: E402
import test_compiler  # noqa: E402
import test_cross_validator  # noqa: E402
import test_linear_tokens  # noqa: E402
import test_parser_grammar  # noqa: E402
import test_relex  # noqa: E402
import test_round_trip_repo  # noqa: E402
import test_token_grammar  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all grammar-tools tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_cli,
        test_compiler,
        test_cross_validator,
        test_linear_tokens,
        test_parser_grammar,
        test_relex,
        test_round_trip_repo,
        test_token_grammar,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
