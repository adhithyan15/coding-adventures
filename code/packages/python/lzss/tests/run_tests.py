"""Unified TAP v14 test runner for ``lzss``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_hostile_headers  # noqa: E402
import test_lzss  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all lzss tests into one deterministic Suite."""
    suite = Suite()
    register_module(suite, test_hostile_headers)
    register_module(suite, test_lzss)
    test_lzss.register_parametrized(suite)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
