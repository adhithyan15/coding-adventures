"""Unified TAP v14 test runner for ``symbolic-vm``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_arctan_integral  # noqa: E402
import test_cas_handlers  # noqa: E402
import test_end_to_end  # noqa: E402
import test_hermite  # noqa: E402
import test_ibp  # noqa: E402
import test_if  # noqa: E402
import test_integrate  # noqa: E402
import test_mixed_integral  # noqa: E402
import test_n_variate_factor  # noqa: E402
import test_phase3  # noqa: E402
import test_phase4  # noqa: E402
import test_phase5  # noqa: E402
import test_phase6  # noqa: E402
import test_phase7  # noqa: E402
import test_phase8  # noqa: E402
import test_phase9  # noqa: E402
import test_phase10  # noqa: E402
import test_phase11  # noqa: E402
import test_phase12  # noqa: E402
import test_phase13  # noqa: E402
import test_phase14  # noqa: E402
import test_phase15  # noqa: E402
import test_phase16  # noqa: E402
import test_phase17  # noqa: E402
import test_phase22  # noqa: E402
import test_phase23  # noqa: E402
import test_phase24  # noqa: E402
import test_phase25  # noqa: E402
import test_phase26  # noqa: E402
import test_phase26_log_power  # noqa: E402
import test_phase27  # noqa: E402
import test_phase27_trig_log  # noqa: E402
import test_phase28  # noqa: E402
import test_phase28_ibp  # noqa: E402
import test_phase29  # noqa: E402
import test_phase30  # noqa: E402
import test_phase31  # noqa: E402
import test_phase32  # noqa: E402
import test_phase33  # noqa: E402
import test_phase34_weierstrass  # noqa: E402
import test_phase_g  # noqa: E402
import test_polynomial_bridge  # noqa: E402
import test_rothstein_trager  # noqa: E402
import test_strict_backend  # noqa: E402
import test_symbolic_backend  # noqa: E402
import test_weierstrass_symbolic_coefficients  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all symbolic-vm tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_arctan_integral,
        test_cas_handlers,
        test_end_to_end,
        test_hermite,
        test_ibp,
        test_if,
        test_integrate,
        test_mixed_integral,
        test_n_variate_factor,
        test_phase10,
        test_phase11,
        test_phase12,
        test_phase13,
        test_phase14,
        test_phase15,
        test_phase16,
        test_phase17,
        test_phase22,
        test_phase23,
        test_phase24,
        test_phase25,
        test_phase26,
        test_phase26_log_power,
        test_phase27,
        test_phase27_trig_log,
        test_phase28,
        test_phase28_ibp,
        test_phase29,
        test_phase3,
        test_phase30,
        test_phase31,
        test_phase32,
        test_phase33,
        test_phase34_weierstrass,
        test_phase4,
        test_phase5,
        test_phase6,
        test_phase7,
        test_phase8,
        test_phase9,
        test_phase_g,
        test_polynomial_bridge,
        test_rothstein_trager,
        test_strict_backend,
        test_symbolic_backend,
        test_weierstrass_symbolic_coefficients,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
