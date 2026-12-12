"""Combined TAP v14 test runner for cas-summation."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_geometric_sum import (  # noqa: E402
    register_tests as register_geometric_sum_tests,
)
from test_gosper import register_tests as register_gosper_tests  # noqa: E402
from test_poly_sum import register_tests as register_poly_sum_tests  # noqa: E402
from test_product_eval import (  # noqa: E402
    register_tests as register_product_eval_tests,
)
from test_series_closed_forms import (  # noqa: E402
    register_tests as register_series_closed_forms_tests,
)
from test_special_sums import (  # noqa: E402
    register_tests as register_special_sums_tests,
)
from test_summation import register_tests as register_summation_tests  # noqa: E402


def main() -> int:
    """Execute all cas-summation test suites."""
    suite = Suite()
    register_geometric_sum_tests(suite)
    register_gosper_tests(suite)
    register_poly_sum_tests(suite)
    register_product_eval_tests(suite)
    register_series_closed_forms_tests(suite)
    register_special_sums_tests(suite)
    register_summation_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
