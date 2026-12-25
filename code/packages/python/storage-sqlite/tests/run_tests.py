"""Unified TAP v14 test runner for ``storage-sqlite``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_backend  # noqa: E402
import test_backend_index  # noqa: E402
import test_btree  # noqa: E402
import test_durability  # noqa: E402
import test_freelist  # noqa: E402
import test_header  # noqa: E402
import test_index_tree  # noqa: E402
import test_pager  # noqa: E402
import test_record  # noqa: E402
import test_review_findings  # noqa: E402
import test_schema  # noqa: E402
import test_varint  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all storage-sqlite tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_backend,
        test_backend_index,
        test_btree,
        test_durability,
        test_freelist,
        test_header,
        test_index_tree,
        test_pager,
        test_record,
        test_review_findings,
        test_schema,
        test_varint,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
