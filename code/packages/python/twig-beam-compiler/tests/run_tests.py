"""Unified TAP v14 test runner for ``twig-beam-compiler``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_compile  # noqa: E402
import test_multi_module_beam  # noqa: E402
import test_real_erl  # noqa: E402
import test_stdlib_beam  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all twig-beam-compiler tests into one deterministic Suite."""
    suite = Suite()
    fixtures = {
        "two_module_dir": test_multi_module_beam.make_two_module_dir,
        "three_module_dir": test_multi_module_beam.make_three_module_dir,
        "single_dep_dir": test_multi_module_beam.make_single_dep_dir,
        "recursive_dep_dir": test_multi_module_beam.make_recursive_dep_dir,
        "multi_call_dir": test_multi_module_beam.make_multi_call_dir,
    }
    for mod in (
        test_compile,
        test_multi_module_beam,
        test_real_erl,
        test_stdlib_beam,
    ):
        register_module(suite, mod, fixtures=fixtures)
    test_compile.register_parametrized(suite)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
