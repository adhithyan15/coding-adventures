"""Unified TAP v14 test runner for ``ir-to-wasm-compiler``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_codegen_generator  # noqa: E402
import test_ir_to_wasm_compiler  # noqa: E402
import test_oct_8bit_e2e  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all ir-to-wasm-compiler tests into one deterministic Suite."""
    suite = Suite()
    for mod in (test_codegen_generator, test_ir_to_wasm_compiler, test_oct_8bit_e2e):
        register_module(suite, mod)
        reg_param = getattr(mod, "register_parametrized", None)
        if callable(reg_param):
            reg_param(suite)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
