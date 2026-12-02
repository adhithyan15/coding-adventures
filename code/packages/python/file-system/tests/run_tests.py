"""Unified TAP v14 test runner for ``file-system``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_block_bitmap  # noqa: E402
import test_directory  # noqa: E402
import test_file_descriptor  # noqa: E402
import test_inode  # noqa: E402
import test_inode_table  # noqa: E402
import test_superblock  # noqa: E402
import test_vfs  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all file-system tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_block_bitmap,
        test_directory,
        test_file_descriptor,
        test_inode,
        test_inode_table,
        test_superblock,
        test_vfs,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
