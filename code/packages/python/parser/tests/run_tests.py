"""Unified TAP v14 test runner for ``parser``."""

from __future__ import annotations

import functools
import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_grammar_parser  # noqa: E402
import test_lex_error  # noqa: E402
import test_parser  # noqa: E402
import test_relex  # noqa: E402
import test_relex_differential  # noqa: E402
import test_relex_hardening  # noqa: E402
import test_relex_oracle  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all parser tests into one deterministic Suite."""
    suite = Suite()
    fixtures = {
        "grammar": functools.cache(test_grammar_parser.grammar),
        "starlark_grammar": functools.cache(
            test_grammar_parser.TestStarlarkPipeline().starlark_grammar
        ),
        "starlark_tokens": functools.cache(
            test_grammar_parser.TestStarlarkPipeline().starlark_tokens
        ),
    }
    register_module(suite, test_grammar_parser, fixtures=fixtures)
    register_module(suite, test_parser)
    register_module(suite, test_lex_error)
    register_module(suite, test_relex)
    register_module(suite, test_relex_oracle)
    register_module(suite, test_relex_hardening)
    register_module(suite, test_relex_differential)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
