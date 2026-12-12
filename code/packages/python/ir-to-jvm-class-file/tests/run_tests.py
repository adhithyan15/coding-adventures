"""Unified TAP v14 test runner for ``ir-to-jvm-class-file``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_codegen_generator  # noqa: E402
import test_cross_module_call  # noqa: E402
import test_ir_to_jvm_class_file  # noqa: E402
import test_oct_8bit_e2e  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all ir-to-jvm-class-file tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_codegen_generator,
        test_cross_module_call,
        test_ir_to_jvm_class_file,
        test_oct_8bit_e2e,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
