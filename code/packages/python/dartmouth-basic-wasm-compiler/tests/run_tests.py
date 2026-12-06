"""Combined TAP v14 test runner for dartmouth-basic-wasm-compiler."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main


def main() -> int:
    """Execute all dartmouth-basic-wasm-compiler test suites."""
    tests_dir = str(Path(__file__).resolve().parent)
    if tests_dir not in sys.path:
        sys.path.insert(0, tests_dir)

    import test_dartmouth_basic_wasm_compiler

    suite = Suite()
    test_dartmouth_basic_wasm_compiler.register_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
