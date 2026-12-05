"""Unified TAP v14 test runner for ``warrant-oracle``."""

from __future__ import annotations

import os
import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
_PKG_ROOT = _TESTS_DIR.parent
_SRC_DIR = _PKG_ROOT / "src"
_BOOTSTRAP_SRC = _PKG_ROOT.parent / "test-bootstrap" / "src"

for _p in (str(_TESTS_DIR), str(_SRC_DIR)):
    if _p not in sys.path:
        sys.path.insert(0, _p)

_existing_pp = [
    p for p in os.environ.get("PYTHONPATH", "").split(os.pathsep) if p
]
_abs_entries = [str(_SRC_DIR), str(_BOOTSTRAP_SRC)]
for _entry in _existing_pp:
    _resolved = str((_PKG_ROOT / _entry).resolve()) if not os.path.isabs(_entry) else _entry
    if _resolved not in _abs_entries:
        _abs_entries.append(_resolved)
os.environ["PYTHONPATH"] = os.pathsep.join(_abs_entries)

import conftest  # noqa: E402
import test_accept_blind  # noqa: E402
import test_admit_calls  # noqa: E402
import test_bind_names  # noqa: E402
import test_bindings_v2  # noqa: E402
import test_cli_emit  # noqa: E402
import test_conformance  # noqa: E402
import test_conformance_binding  # noqa: E402
import test_conformance_cross  # noqa: E402
import test_conformance_mutants  # noqa: E402
import test_conformance_tables  # noqa: E402
import test_controls_v2  # noqa: E402
import test_corpus_v1  # noqa: E402
import test_cv2_16_21_checks  # noqa: E402
import test_cv2_16_22_checks  # noqa: E402
import test_cv2_16_23_checks  # noqa: E402
import test_data_eval  # noqa: E402
import test_data_eval_dump  # noqa: E402
import test_data_forms_dump  # noqa: E402
import test_data_lowering  # noqa: E402
import test_descriptor_r103  # noqa: E402
import test_domains  # noqa: E402
import test_fixed_domains  # noqa: E402
import test_fixed_dump  # noqa: E402
import test_fixed_eval  # noqa: E402
import test_fixed_eval_dump  # noqa: E402
import test_fixed_faults  # noqa: E402
import test_fixed_followups  # noqa: E402
import test_fixed_lowering  # noqa: E402
import test_fixed_lzw  # noqa: E402
import test_fixed_requires_cost  # noqa: E402
import test_fixed_verify  # noqa: E402
import test_gaps_s4b  # noqa: E402
import test_int_not_in_corpus  # noqa: E402
import test_ir_eval  # noqa: E402
import test_lexer  # noqa: E402
import test_lower  # noqa: E402
import test_lowering_refusals  # noqa: E402
import test_off_by_one_consumed  # noqa: E402
import test_omit_example  # noqa: E402
import test_parser  # noqa: E402
import test_profile_header  # noqa: E402
import test_review_fixes  # noqa: E402
import test_s5e_vectors  # noqa: E402
import test_s10d_vectors  # noqa: E402
import test_scalar_faults  # noqa: E402
import test_stream  # noqa: E402
import test_suites  # noqa: E402
import test_tuple_dump  # noqa: E402
import test_tuple_eval  # noqa: E402
import test_tuple_faults  # noqa: E402
import test_tuple_lowering  # noqa: E402
import test_verify_v2  # noqa: E402
from _harness import FixtureManager, register_module  # noqa: E402

_MODULES = (
    test_accept_blind,
    test_admit_calls,
    test_bind_names,
    test_bindings_v2,
    test_cli_emit,
    test_conformance,
    test_conformance_binding,
    test_conformance_cross,
    test_conformance_mutants,
    test_conformance_tables,
    test_controls_v2,
    test_corpus_v1,
    test_cv2_16_21_checks,
    test_cv2_16_22_checks,
    test_cv2_16_23_checks,
    test_data_eval,
    test_data_eval_dump,
    test_data_forms_dump,
    test_data_lowering,
    test_descriptor_r103,
    test_domains,
    test_fixed_domains,
    test_fixed_dump,
    test_fixed_eval,
    test_fixed_eval_dump,
    test_fixed_faults,
    test_fixed_followups,
    test_fixed_lowering,
    test_fixed_lzw,
    test_fixed_requires_cost,
    test_fixed_verify,
    test_gaps_s4b,
    test_int_not_in_corpus,
    test_ir_eval,
    test_lexer,
    test_lower,
    test_lowering_refusals,
    test_off_by_one_consumed,
    test_omit_example,
    test_parser,
    test_profile_header,
    test_review_fixes,
    test_s10d_vectors,
    test_s5e_vectors,
    test_scalar_faults,
    test_stream,
    test_suites,
    test_tuple_dump,
    test_tuple_eval,
    test_tuple_faults,
    test_tuple_lowering,
    test_verify_v2,
)


def build_suite(manager: FixtureManager) -> Suite:
    """Collect all warrant-oracle tests into one deterministic ``Suite``."""
    suite = Suite()
    for mod in _MODULES:
        register_module(suite, mod, manager)
    return suite


def main() -> int:
    """Run the warrant-oracle test suite inside a session ``FixtureManager``."""
    with FixtureManager(conftest) as manager:
        return run_main(build_suite(manager))


if __name__ == "__main__":
    raise SystemExit(main())
