"""Combined TAP v14 test runner for codegen-core."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_cir import register_tests as register_cir_tests  # noqa: E402
from test_cir_pipeline import (  # noqa: E402
    register_tests as register_cir_pipeline_tests,
)
from test_codegen_generator import (  # noqa: E402
    register_tests as register_codegen_generator_tests,
)
from test_ir_pipeline import (  # noqa: E402
    register_tests as register_ir_pipeline_tests,
)
from test_optimizer import register_tests as register_optimizer_tests  # noqa: E402
from test_registry import register_tests as register_registry_tests  # noqa: E402


def main() -> int:
    """Execute all codegen-core test suites."""
    suite = Suite()
    register_cir_tests(suite)
    register_cir_pipeline_tests(suite)
    register_codegen_generator_tests(suite)
    register_ir_pipeline_tests(suite)
    register_optimizer_tests(suite)
    register_registry_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
