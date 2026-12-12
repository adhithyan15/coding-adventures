"""Unified TAP v14 test runner for ``wasm-runtime``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_runtime  # noqa: E402
import test_square  # noqa: E402
import test_wasi  # noqa: E402
import test_wasi_tier3  # noqa: E402
import test_wasm_runtime  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all wasm-runtime tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_runtime,
        test_square,
        test_wasi,
        test_wasi_tier3,
        test_wasm_runtime,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
