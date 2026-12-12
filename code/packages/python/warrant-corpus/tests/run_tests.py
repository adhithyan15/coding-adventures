"""Unified TAP v14 test runner for ``warrant-corpus``."""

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

# Subprocesses spawned by tests (e.g. ``sabotage``) may run from other working
# directories, so ensure PYTHONPATH carries absolute src paths.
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
import test_binding  # noqa: E402
import test_cli  # noqa: E402
import test_conformance_fixture  # noqa: E402
import test_corpus  # noqa: E402
import test_domains  # noqa: E402
import test_faults  # noqa: E402
import test_hardening  # noqa: E402
import test_ir  # noqa: E402
import test_isolation  # noqa: E402
import test_manifest  # noqa: E402
import test_runner  # noqa: E402
import test_session  # noqa: E402
import test_tfv  # noqa: E402
import test_v2_binding  # noqa: E402
import test_v2_chunks  # noqa: E402
import test_v2_conformance  # noqa: E402
import test_v2_corpora  # noqa: E402
import test_v2_domains  # noqa: E402
import test_v2_erratum_16_22  # noqa: E402
import test_v2_erratum_16_23  # noqa: E402
import test_v2_falsification  # noqa: E402
import test_v2_faults  # noqa: E402
import test_v2_fixed  # noqa: E402
import test_v2_followup_checks  # noqa: E402
import test_v2_ir  # noqa: E402
import test_v2_lane_checks  # noqa: E402
import test_v2_review  # noqa: E402
import test_v2_tuple  # noqa: E402
import test_v2_values  # noqa: E402
import test_values  # noqa: E402
from _harness import FixtureManager, register_module  # noqa: E402

_MODULES = (
    test_binding,
    test_cli,
    test_conformance_fixture,
    test_corpus,
    test_domains,
    test_faults,
    test_hardening,
    test_ir,
    test_isolation,
    test_manifest,
    test_runner,
    test_session,
    test_tfv,
    test_v2_chunks,
    test_v2_binding,
    test_v2_conformance,
    test_v2_corpora,
    test_v2_domains,
    test_v2_erratum_16_22,
    test_v2_erratum_16_23,
    test_v2_falsification,
    test_v2_faults,
    test_v2_fixed,
    test_v2_followup_checks,
    test_v2_ir,
    test_v2_lane_checks,
    test_v2_review,
    test_v2_tuple,
    test_v2_values,
    test_values,
)


def build_suite(manager: FixtureManager) -> Suite:
    """Collect all warrant-corpus tests into one deterministic ``Suite``."""
    suite = Suite()
    for mod in _MODULES:
        register_module(suite, mod, manager)
    return suite


def main() -> int:
    """Run the warrant-corpus test suite inside a session ``FixtureManager``."""
    with FixtureManager(conftest) as manager:
        return run_main(build_suite(manager))


if __name__ == "__main__":
    raise SystemExit(main())
