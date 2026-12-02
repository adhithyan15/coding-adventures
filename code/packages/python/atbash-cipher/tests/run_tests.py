"""Unified TAP v14 test runner for ``atbash-cipher``."""

from __future__ import annotations

import sys
from pathlib import Path

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_atbash_cipher  # noqa: E402
import test_cipher  # noqa: E402
import test_generated_classical_cipher_fixture  # noqa: E402


def build_suite() -> Suite:
    """Collect all Atbash cipher and generated-fixture tests into one Suite."""
    suite = Suite()
    test_atbash_cipher.register(suite)
    test_cipher.register(suite)

    def _run_fixture(_ctx: Ctx) -> HarnessVerdict:
        try:
            test_generated_classical_cipher_fixture.test_generated_classical_cipher_fixture()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    suite.add("generated/test_generated_classical_cipher_fixture", _run_fixture)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
