"""Unified TAP v14 test runner for ``virtual-memory``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_frame_allocator  # noqa: E402
import test_mmu  # noqa: E402
import test_multi_level_page_table  # noqa: E402
import test_page_table  # noqa: E402
import test_page_table_entry  # noqa: E402
import test_replacement  # noqa: E402
import test_tlb  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all virtual-memory tests into one deterministic ``Suite``."""
    suite = Suite()
    for mod in (
        test_frame_allocator,
        test_page_table_entry,
        test_page_table,
        test_multi_level_page_table,
        test_tlb,
        test_replacement,
        test_mmu,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
