"""Unified TAP v14 test runner for ``brainfuck-iir-compiler``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_compile  # noqa: E402
import test_execute  # noqa: E402
import test_jit  # noqa: E402
import test_vm  # noqa: E402
from _bootstrap_helpers import register_module, wrap_test  # noqa: E402


def build_suite() -> Suite:
    """Collect all Brainfuck IIR compiler tests into one deterministic Suite."""
    suite = Suite()
    register_module(suite, test_compile)
    register_module(
        suite, test_execute, exclude={"test_matches_reference_interpreter"}
    )
    for idx, (source, input_bytes) in enumerate(test_execute.REFERENCE_PARITY_CASES):

        def _parity_case(src: str = source, inp: bytes = input_bytes) -> None:
            test_execute.test_matches_reference_interpreter(src, inp)

        suite.add(
            f"test_execute/test_matches_reference_interpreter/{idx}",
            wrap_test(_parity_case),
        )
    register_module(suite, test_jit)
    register_module(suite, test_vm)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
