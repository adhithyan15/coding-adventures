"""Combined TAP v14 test runner for cli-builder."""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_errors import register_tests as register_errors_tests  # noqa: E402
from test_flag_validator import (  # noqa: E402
    register_tests as register_flag_validator_tests,
)
from test_help_generator import (  # noqa: E402
    register_tests as register_help_generator_tests,
)
from test_parser import register_tests as register_parser_tests  # noqa: E402
from test_positional_resolver import (  # noqa: E402
    register_tests as register_positional_resolver_tests,
)
from test_spec_loader import register_tests as register_spec_loader_tests  # noqa: E402
from test_token_classifier import (  # noqa: E402
    register_tests as register_token_classifier_tests,
)
from test_v11_features import (  # noqa: E402
    register_tests as register_v11_features_tests,
)
from test_validate import register_tests as register_validate_tests  # noqa: E402


def main() -> int:
    """Execute all cli-builder test suites."""
    suite = Suite()
    register_errors_tests(suite)
    register_flag_validator_tests(suite)
    register_help_generator_tests(suite)
    register_parser_tests(suite)
    register_positional_resolver_tests(suite)
    register_spec_loader_tests(suite)
    register_token_classifier_tests(suite)
    register_v11_features_tests(suite)
    register_validate_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
