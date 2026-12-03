"""Unified TAP v14 test runner for ``vm-type-suggestions``."""

from __future__ import annotations

import inspect
import sys
from collections.abc import Callable
from pathlib import Path
from types import ModuleType
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import conftest  # noqa: E402
import test_suggest  # noqa: E402
import test_types  # noqa: E402


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def _register_module(suite: Suite, mod: ModuleType) -> None:
    """Register every ``Test*`` method defined in ``mod``."""
    for name, obj in mod.__dict__.items():
        if not (name.startswith("Test") and isinstance(obj, type) and obj.__module__ == mod.__name__):
            continue
        for method_name, member in obj.__dict__.items():
            if not (method_name.startswith("test_") and callable(member)):
                continue
            params = [p for p in inspect.signature(member).parameters if p != "self"]

            def _call(
                cls: type[Any] = obj,
                m: str = method_name,
                pnames: list[str] = params,
            ) -> None:
                inst = cls()
                kwargs: dict[str, Any] = {}
                for pname in pnames:
                    if hasattr(inst, pname):
                        kwargs[pname] = getattr(inst, pname)()
                    elif hasattr(conftest, pname):
                        kwargs[pname] = getattr(conftest, pname)()
                    else:
                        raise KeyError(f"Unknown fixture {pname!r}")
                getattr(inst, m)(**kwargs)

            suite.add(f"{mod.__name__}/{obj.__name__}.{method_name}", _wrap(_call))


def build_suite() -> Suite:
    """Collect all vm-type-suggestions tests into one deterministic ``Suite``."""
    suite = Suite()
    _register_module(suite, test_types)
    _register_module(suite, test_suggest)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
