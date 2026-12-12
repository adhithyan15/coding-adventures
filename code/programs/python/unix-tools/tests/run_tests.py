"""Unified TAP v14 test runner for unix-tools."""

from __future__ import annotations

import importlib
import sys
from pathlib import Path

from _harness import register_module
from coding_adventures_test_bootstrap import Suite, run_main

_WINDOWS_IGNORED_MODULES = frozenset(
    {
        "test_chmod",
        "test_chown",
        "test_env",
        "test_ls",
        "test_realpath",
        "test_tty",
    }
)


def build_suite() -> Suite:
    """Collect all unix-tools test modules into one deterministic Suite."""
    suite = Suite()
    tests_dir = Path(__file__).resolve().parent
    for path in sorted(tests_dir.glob("test_*.py")):
        mod_name = path.stem
        if sys.platform == "win32" and mod_name in _WINDOWS_IGNORED_MODULES:
            continue
        mod = importlib.import_module(mod_name)
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
