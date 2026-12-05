"""Unified TAP v14 test runner for ``apple-m1-simulator``."""

from __future__ import annotations

import inspect
import sys
from collections.abc import Callable
from pathlib import Path
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import conftest  # noqa: E402
import test_instructions  # noqa: E402
import test_protocol  # noqa: E402


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def _register_module(suite: Suite, mod: Any) -> None:
    """Register every top-level ``test_*`` function defined in ``mod``."""
    mod_label = mod.__name__
    for name, obj in mod.__dict__.items():
        if (
            name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            params = inspect.signature(obj).parameters
            if "sim" in params:

                def _call_with_sim(fn: Callable[..., None] = obj) -> None:
                    fn(conftest.sim())

                suite.add(f"{mod_label}/{name}", _wrap(_call_with_sim))
            else:
                suite.add(f"{mod_label}/{name}", _wrap(obj))


def build_suite() -> Suite:
    """Collect all Apple M1 simulator tests into one deterministic Suite."""
    suite = Suite()
    for mod in (test_instructions, test_protocol):
        _register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
