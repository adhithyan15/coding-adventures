"""Unified TAP v14 test runner for ``twig``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_free_vars  # noqa: E402
import test_heap  # noqa: E402
import test_host_calls  # noqa: E402
import test_integration  # noqa: E402
import test_lexer  # noqa: E402
import test_module_resolver  # noqa: E402
import test_parser  # noqa: E402
import test_stdlib  # noqa: E402
from _harness import register_module  # noqa: E402

from twig import TwigVM  # noqa: E402
from twig.module_resolver import resolve_modules  # noqa: E402


def _stdlib_module(name: str):
    modules = resolve_modules(name, search_paths=[])
    return next(m for m in modules if m.name == name)


def build_suite() -> Suite:
    """Collect all twig tests into one deterministic Suite."""
    suite = Suite()
    fixtures = {
        "vm": TwigVM,
        "io_module": lambda: _stdlib_module("stdlib/io"),
        "list_module": lambda: _stdlib_module("stdlib/list"),
        "print_module": lambda: _stdlib_module("stdlib/print"),
    }
    for mod in (
        test_free_vars,
        test_heap,
        test_host_calls,
        test_integration,
        test_lexer,
        test_module_resolver,
        test_parser,
        test_stdlib,
    ):
        register_module(suite, mod, fixtures=fixtures)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
