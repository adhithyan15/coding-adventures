"""Unified TAP v14 test runner for ``mini-sqlite``."""

from __future__ import annotations

import importlib
import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all mini-sqlite tests into one deterministic Suite."""
    suite = Suite()
    for test_path in sorted(_TESTS_DIR.glob("test_*.py"), key=lambda p: p.name):
        mod = importlib.import_module(test_path.stem)
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
