"""Unified TAP v14 test runner for ``lexer``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_f12_alldiff  # noqa: E402
import test_f12_incremental  # noqa: E402
import test_f12_scan_cache  # noqa: E402
import test_grammar_lexer  # noqa: E402
import test_lexer  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all lexer tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_grammar_lexer,
        test_lexer,
        test_f12_incremental,
        test_f12_scan_cache,
        test_f12_alldiff,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
