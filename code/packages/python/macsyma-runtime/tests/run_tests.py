"""Unified TAP v14 test runner for ``macsyma-runtime``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_backend_history_lookup  # noqa: E402
import test_backend_init  # noqa: E402
import test_cas_handlers  # noqa: E402
import test_cas_pipeline  # noqa: E402
import test_control_flow  # noqa: E402
import test_display_suppress  # noqa: E402
import test_ev  # noqa: E402
import test_float_numer  # noqa: E402
import test_history  # noqa: E402
import test_kill  # noqa: E402
import test_load_package  # noqa: E402
import test_name_table  # noqa: E402
import test_ode_wiring  # noqa: E402
import test_pipeline_elliptic_e_pi  # noqa: E402
import test_presentation  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all macsyma-runtime tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_backend_history_lookup,
        test_backend_init,
        test_cas_handlers,
        test_cas_pipeline,
        test_control_flow,
        test_display_suppress,
        test_ev,
        test_float_numer,
        test_history,
        test_kill,
        test_load_package,
        test_name_table,
        test_ode_wiring,
        test_pipeline_elliptic_e_pi,
        test_presentation,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
