"""Unified TAP v14 test runner for ``fpga``.

Runs every test module on the zero-dependency ``coding_adventures_test_bootstrap``
harness.  Both plain ``test_*`` functions and ``Test*`` classes (with an optional
``setup_method``/``teardown_method``) are collected, mirroring what the previous
suite discovered.  Usage::

    PYTHONPATH="src:../test-bootstrap/src:..." python3 tests/run_tests.py [--seed N]
"""

from __future__ import annotations

import sys
from collections.abc import Callable
from pathlib import Path
from types import ModuleType

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_bitstream  # noqa: E402
import test_clb  # noqa: E402
import test_examples  # noqa: E402
import test_fabric  # noqa: E402
import test_io_block  # noqa: E402
import test_lut  # noqa: E402
import test_slice  # noqa: E402
import test_switch_matrix  # noqa: E402

_MODULES = (
    test_bitstream,
    test_clb,
    test_examples,
    test_fabric,
    test_io_block,
    test_lut,
    test_slice,
    test_switch_matrix,
)


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test callable to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def _method_runner(cls: type, method_name: str) -> Callable[[], None]:
    """Build a callable that runs one ``Test*`` method on a fresh instance."""

    def _call() -> None:
        instance = cls()
        setup = getattr(instance, "setup_method", None)
        if callable(setup):
            setup()
        try:
            getattr(instance, method_name)()
        finally:
            teardown = getattr(instance, "teardown_method", None)
            if callable(teardown):
                teardown()

    return _call


def _register_module(suite: Suite, mod: ModuleType) -> None:
    """Register top-level ``test_*`` functions and ``Test*`` class methods."""
    label = mod.__name__
    for name, obj in list(mod.__dict__.items()):
        if getattr(obj, "__module__", None) != mod.__name__:
            continue
        if name.startswith("test_") and callable(obj) and not isinstance(obj, type):
            suite.add(f"{label}/{name}", _wrap(obj))
        elif name.startswith("Test") and isinstance(obj, type):
            for member_name, member in list(obj.__dict__.items()):
                if member_name.startswith("test_") and callable(member):
                    suite.add(
                        f"{label}/{name}.{member_name}",
                        _wrap(_method_runner(obj, member_name)),
                    )


def build_suite() -> Suite:
    """Collect every test of the package into one deterministic ``Suite``."""
    suite = Suite()
    for mod in _MODULES:
        _register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
