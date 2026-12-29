"""Combined TAP v14 runner for ca-capability-analyzer."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_analyzer_and_cli  # noqa: E402
import test_cwe_detectors  # noqa: E402
import test_device  # noqa: E402
import test_frozen_tables  # noqa: E402
import test_hostile_inputs  # noqa: E402
import test_pbt  # noqa: E402
import test_repository_manifests  # noqa: E402
import test_scanner_capabilities  # noqa: E402
import test_self_and_bootstrap_analysis  # noqa: E402
import test_taxonomy  # noqa: E402
import test_types_and_manifest  # noqa: E402
from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402


def main() -> int:
    """Execute every ca-capability-analyzer test module in one deterministic suite."""
    suite = Suite()
    test_analyzer_and_cli.register_tests(suite)
    test_cwe_detectors.register_tests(suite)
    test_device.register_tests(suite)
    test_frozen_tables.register_tests(suite)
    test_hostile_inputs.register_tests(suite)
    test_pbt.register_tests(suite)
    test_repository_manifests.register_tests(suite)
    test_scanner_capabilities.register_tests(suite)
    test_self_and_bootstrap_analysis.register_tests(suite)
    test_taxonomy.register_tests(suite)
    test_types_and_manifest.register_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
