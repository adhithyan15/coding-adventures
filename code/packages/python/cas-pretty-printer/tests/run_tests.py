"""Combined TAP v14 test runner for cas-pretty-printer."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_box import register_tests as register_box_tests  # noqa: E402
from test_dialect_extensibility import (  # noqa: E402
    register_tests as register_dialect_extensibility_tests,
)
from test_lisp_dialect import register_tests as register_lisp_tests  # noqa: E402
from test_macsyma_dialect import register_tests as register_macsyma_tests  # noqa: E402
from test_mathematica_dialect import (  # noqa: E402
    register_tests as register_mathematica_tests,
)


def main() -> int:
    """Execute all cas-pretty-printer test suites."""
    suite = Suite()
    register_box_tests(suite)
    register_dialect_extensibility_tests(suite)
    register_lisp_tests(suite)
    register_macsyma_tests(suite)
    register_mathematica_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
