"""Unified TAP v14 test runner for ``sql-vm``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import conftest  # noqa: E402
import test_aggregates  # noqa: E402
import test_cast_numeric_prefix  # noqa: E402
import test_correlated_subquery  # noqa: E402
import test_dml_ddl  # noqa: E402
import test_json_functions  # noqa: E402
import test_operators  # noqa: E402
import test_outer_join  # noqa: E402
import test_printf_q_w_correct  # noqa: E402
import test_replace_empty_and_octal  # noqa: E402
import test_round_half_away_from_zero  # noqa: E402
import test_rowid  # noqa: E402
import test_scalar_functions  # noqa: E402
import test_select  # noqa: E402
import test_substr_edge_cases  # noqa: E402
import test_tier1_features  # noqa: E402
import test_tier2_recursive_cte  # noqa: E402
import test_tier3_window  # noqa: E402
import test_tier4_window_extended  # noqa: E402
import test_update_or_conflict  # noqa: E402
import test_upsert  # noqa: E402
from _harness import collect_fixtures, register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all sql-vm tests into one deterministic Suite."""
    suite = Suite()
    shared = collect_fixtures(conftest)
    for mod in (
        test_aggregates,
        test_cast_numeric_prefix,
        test_correlated_subquery,
        test_dml_ddl,
        test_json_functions,
        test_operators,
        test_outer_join,
        test_printf_q_w_correct,
        test_replace_empty_and_octal,
        test_round_half_away_from_zero,
        test_rowid,
        test_scalar_functions,
        test_select,
        test_substr_edge_cases,
        test_tier1_features,
        test_tier2_recursive_cte,
        test_tier3_window,
        test_tier4_window_extended,
        test_update_or_conflict,
        test_upsert,
    ):
        register_module(suite, mod, shared_fixtures=shared)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
