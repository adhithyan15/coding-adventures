"""Unified TAP v14 test runner for ``native-debug-info``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import conftest  # noqa: E402
import test_codeview  # noqa: E402
import test_dwarf  # noqa: E402
import test_embed  # noqa: E402
import test_leb128  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all native-debug-info tests into one deterministic Suite."""
    fixtures = {
        "fibonacci_reader": conftest.fibonacci_reader,
        "minimal_elf64": conftest.minimal_elf64,
        "minimal_macho64": conftest.minimal_macho64,
        "minimal_pe32plus": conftest.minimal_pe32plus,
    }
    suite = Suite()
    for mod in (test_codeview, test_dwarf, test_embed, test_leb128):
        register_module(suite, mod, fixtures=fixtures)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
