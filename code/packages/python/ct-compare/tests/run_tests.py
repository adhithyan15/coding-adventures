"""Combined TAP v14 test runner for ct-compare.

Run it through the isolated entry script so every import happens under the
private bytecode cache (VER04i 8.1)::

    python tests/warrant_evidence.py exec tests/run_tests.py
"""

from __future__ import annotations

import sys
from pathlib import Path

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

from coding_adventures_test_bootstrap import Suite, run_main  # noqa: E402
from test_bytecode_isolation import (  # noqa: E402
    register_tests as register_bytecode_isolation_tests,
)
from test_ct_compare import register_tests as register_ct_compare_tests  # noqa: E402
from test_entry_shadowing import (  # noqa: E402
    register_tests as register_entry_shadowing_tests,
)
from test_warrant_binding import (  # noqa: E402
    register_tests as register_warrant_binding_tests,
)


def main() -> int:
    """Execute all ct-compare test suites."""
    suite = Suite()
    register_ct_compare_tests(suite)
    register_bytecode_isolation_tests(suite)
    register_entry_shadowing_tests(suite)
    register_warrant_binding_tests(suite)
    return run_main(suite)


if __name__ == "__main__":
    raise SystemExit(main())
