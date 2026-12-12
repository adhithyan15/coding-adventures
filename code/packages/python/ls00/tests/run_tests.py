"""Unified TAP v14 test runner for ``ls00``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_capabilities  # noqa: E402
import test_document_manager  # noqa: E402
import test_parse_cache  # noqa: E402
import test_semantic_tokens  # noqa: E402
import test_server  # noqa: E402
import test_utf16  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all ls00 tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_capabilities,
        test_document_manager,
        test_parse_cache,
        test_semantic_tokens,
        test_server,
        test_utf16,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
