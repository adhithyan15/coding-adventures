"""Unified TAP v14 test runner for ``z80-simulator``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_arithmetic  # noqa: E402
import test_bit_ops  # noqa: E402
import test_block_ops  # noqa: E402
import test_branch  # noqa: E402
import test_exchange  # noqa: E402
import test_flags  # noqa: E402
import test_index_regs  # noqa: E402
import test_interrupts  # noqa: E402
import test_io  # noqa: E402
import test_load_store  # noqa: E402
import test_logical  # noqa: E402
import test_programs  # noqa: E402
import test_protocol  # noqa: E402
import test_rotate_shift  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all z80-simulator tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_arithmetic,
        test_bit_ops,
        test_block_ops,
        test_branch,
        test_exchange,
        test_flags,
        test_index_regs,
        test_interrupts,
        test_io,
        test_load_store,
        test_logical,
        test_programs,
        test_protocol,
        test_rotate_shift,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
