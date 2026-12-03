"""Combined TAP v14 test runner for cas-factor."""

from __future__ import annotations

import sys
from collections.abc import Callable
from pathlib import Path
from types import ModuleType
from typing import Any

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_bzh  # noqa: E402
import test_factor  # noqa: E402
import test_hensel  # noqa: E402
import test_kronecker  # noqa: E402
import test_n_variate_hensel  # noqa: E402
import test_polynomial  # noqa: E402
import test_rational_roots  # noqa: E402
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
        elif (
            isinstance(member, type)
            and name.startswith("Test")
            and member.__module__ == module.__name__
        ):
            for method_name, method in member.__dict__.items():
                if method_name.startswith("test_") and callable(method):

                    def _call(
                        cls: type[Any] = member, mname: str = method_name
                    ) -> None:
                        getattr(cls(), mname)()

                    suite.add(f"{prefix}/{name}.{method_name}", _wrap(_call))


def build_suite() -> Suite:
    """Register all cas-factor tests on a deterministic TAP v14 Suite."""
    suite = Suite()
    for mod_name, module in (
        ("test_bzh", test_bzh),
        ("test_factor", test_factor),
        ("test_hensel", test_hensel),
        ("test_kronecker", test_kronecker),
        ("test_n_variate_hensel", test_n_variate_hensel),
        ("test_polynomial", test_polynomial),
        ("test_rational_roots", test_rational_roots),
    ):
        _register_module(suite, mod_name, module)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
