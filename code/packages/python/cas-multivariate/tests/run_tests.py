"""Combined TAP v14 test runner for cas-multivariate."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_groebner  # noqa: E402
import test_handlers  # noqa: E402
import test_monomial  # noqa: E402
import test_polynomial  # noqa: E402
import test_solve  # noqa: E402
from _bootstrap_helpers import register_module  # noqa: E402
from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402


def build_suite() -> Suite:
    """Register all cas-multivariate tests on a deterministic TAP v14 Suite."""
    suite = Suite()
    for mod_name, module in (
        ("test_groebner", test_groebner),
        ("test_handlers", test_handlers),
        ("test_monomial", test_monomial),
        ("test_polynomial", test_polynomial),
        ("test_solve", test_solve),
    ):
        register_module(suite, mod_name, module)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
