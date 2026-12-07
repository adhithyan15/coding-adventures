"""Unified TAP v14 test runner for ``brainfuck``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_e2e  # noqa: E402
import test_handlers  # noqa: E402
import test_lexer  # noqa: E402
import test_parser  # noqa: E402
import test_translator  # noqa: E402
from _bootstrap_helpers import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all Brainfuck tests into one deterministic Suite."""
    suite = Suite()
    for mod in (test_e2e, test_handlers, test_lexer, test_parser, test_translator):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
