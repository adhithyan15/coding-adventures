"""Unified TAP v14 test runner for ``brainfuck-clr-compiler``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_brainfuck_clr_compiler  # noqa: E402
import test_oct_8bit_e2e  # noqa: E402
from _bootstrap_helpers import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all Brainfuck CLR compiler tests into one deterministic Suite."""
    suite = Suite()
    register_module(suite, test_brainfuck_clr_compiler)
    register_module(suite, test_oct_8bit_e2e)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
