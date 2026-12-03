"""Combined TAP v14 test runner for cas-complex."""

from __future__ import annotations

import sys
from collections.abc import Callable
from pathlib import Path
from types import ModuleType

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_handlers  # noqa: E402
import test_normalize  # noqa: E402
import test_parts  # noqa: E402
import test_power  # noqa: E402
from coding_adventures_test_bootstrap import (  # noqa: E402
    PASS,
    Ctx,
    HarnessVerdict,
    Suite,
    run_main,
)


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    def _body(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _body


def _register_module(suite: Suite, prefix: str, module: ModuleType) -> None:
    for name, member in vars(module).items():
        if name.startswith("test_") and callable(member):
            suite.add(f"{prefix}/{name}", _wrap(member))


def build_suite() -> Suite:
    """Register all cas-complex tests on a deterministic TAP v14 Suite."""
    suite = Suite()
    _register_module(suite, "test_handlers", test_handlers)
    _register_module(suite, "test_normalize", test_normalize)
    _register_module(suite, "test_parts", test_parts)
    _register_module(suite, "test_power", test_power)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
