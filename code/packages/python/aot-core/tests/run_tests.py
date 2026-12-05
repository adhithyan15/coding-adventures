"""Unified TAP v14 test runner for ``aot-core``."""

from __future__ import annotations

import sys
from collections.abc import Callable
from pathlib import Path
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_core  # noqa: E402
import test_infer  # noqa: E402
import test_link  # noqa: E402
import test_snapshot  # noqa: E402
import test_specialise  # noqa: E402
import test_vm_runtime  # noqa: E402


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test method to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def _register_module(suite: Suite, mod: Any) -> None:
    """Register every ``Test*`` class method defined in ``mod``."""
    mod_label = mod.__name__
    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):

                    def _call(cls: type[Any] = obj, method_name: str = name) -> None:
                        getattr(cls(), method_name)()

                    suite.add(f"{mod_label}/{obj.__name__}.{name}", _wrap(_call))


def build_suite() -> Suite:
    """Collect all AOT core tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_core,
        test_infer,
        test_link,
        test_snapshot,
        test_specialise,
        test_vm_runtime,
    ):
        _register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
