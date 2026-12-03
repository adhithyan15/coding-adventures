"""Unified TAP v14 test runner for ``twig-jvm-compiler``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_compile  # noqa: E402
import test_multi_module  # noqa: E402
import test_real_jvm  # noqa: E402
import test_stdlib_jvm  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all twig-jvm-compiler tests into one deterministic Suite."""
    suite = Suite()
    fixtures = {"two_module_dir": test_multi_module.make_two_module_dir}
    for mod in (
        test_compile,
        test_multi_module,
        test_real_jvm,
        test_stdlib_jvm,
    ):
        register_module(suite, mod, fixtures=fixtures)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
