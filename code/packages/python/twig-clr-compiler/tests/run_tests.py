"""Unified TAP v14 test runner for ``twig-clr-compiler``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_compile  # noqa: E402
import test_multi_module_clr  # noqa: E402
import test_real_dotnet  # noqa: E402
import test_stdlib_clr  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all twig-clr-compiler tests into one deterministic Suite."""
    suite = Suite()
    fixtures = {
        "two_module_dir": test_multi_module_clr.make_two_module_dir,
        "three_module_dir": test_multi_module_clr.make_three_module_dir,
        "host_call_dir": test_multi_module_clr.make_host_call_dir,
        "host_and_dep_dir": test_multi_module_clr.make_host_and_dep_dir,
    }
    for mod in (
        test_compile,
        test_multi_module_clr,
        test_real_dotnet,
        test_stdlib_clr,
    ):
        register_module(suite, mod, fixtures=fixtures)
    test_compile.register_parametrized(suite)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
