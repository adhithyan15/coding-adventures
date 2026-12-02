"""Combined TAP v14 test runner for code-packager."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_artifact import register_tests as register_artifact_tests  # noqa: E402
from test_elf64 import register_tests as register_elf64_tests  # noqa: E402
from test_errors import register_tests as register_errors_tests  # noqa: E402
from test_intel_hex import register_tests as register_intel_hex_tests  # noqa: E402
from test_macho64 import register_tests as register_macho64_tests  # noqa: E402
from test_pe import register_tests as register_pe_tests  # noqa: E402
from test_protocol import register_tests as register_protocol_tests  # noqa: E402
from test_raw import register_tests as register_raw_tests  # noqa: E402
from test_target import register_tests as register_target_tests  # noqa: E402
from test_wasm import register_tests as register_wasm_tests  # noqa: E402


def main() -> int:
    """Execute all code-packager test suites."""
    suite = Suite()
    register_artifact_tests(suite)
    register_elf64_tests(suite)
    register_errors_tests(suite)
    register_intel_hex_tests(suite)
    register_macho64_tests(suite)
    register_pe_tests(suite)
    register_protocol_tests(suite)
    register_raw_tests(suite)
    register_target_tests(suite)
    register_wasm_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
