"""Unified TAP v14 test runner for ``vigenere-cipher``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_cr03_conformance  # noqa: E402
import test_generated_classical_cipher_fixture  # noqa: E402
import test_vigenere_cipher  # noqa: E402
from _harness import register_module  # noqa: E402


def build_suite() -> Suite:
    """Collect all vigenere-cipher tests into one deterministic ``Suite``."""
    suite = Suite()
    for mod in (
        test_vigenere_cipher,
        test_cr03_conformance,
        test_generated_classical_cipher_fixture,
    ):
        register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
