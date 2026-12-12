"""Unified TAP v14 test runner for ``gfm-parser``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_commonmark_spec  # noqa: E402
import test_parse  # noqa: E402
from _harness import register_module, sanitize_test_id, wrap_test  # noqa: E402


def build_suite() -> Suite:
    """Collect all gfm-parser tests into one deterministic Suite."""
    suite = Suite()
    for example in test_commonmark_spec._SPEC_EXAMPLES:
        section = sanitize_test_id(str(example["section"]))
        ex_num = example["example"]

        def _call_example(ex: dict = example) -> None:
            test_commonmark_spec.test_commonmark_spec_example(ex)

        suite.add(
            f"test_commonmark_spec/example_{ex_num}_{section}",
            wrap_test(_call_example),
        )
    register_module(suite, test_parse)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
