"""Unified TAP v14 test runner for ``bytecode-compiler``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_clr_compiler  # noqa: E402
import test_compiler  # noqa: E402
import test_generic_compiler  # noqa: E402
import test_jvm_compiler  # noqa: E402
import test_wasm_compiler  # noqa: E402
from _bootstrap_helpers import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all bytecode-compiler tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_clr_compiler,
        test_compiler,
        test_generic_compiler,
        test_jvm_compiler,
        test_wasm_compiler,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
