"""Unified TAP v14 test runner for ``branch-predictor``."""

from __future__ import annotations

import sys
from collections.abc import Callable
from pathlib import Path
from types import ModuleType
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite, run_main

_TESTS_DIR = Path(__file__).resolve().parent
if str(_TESTS_DIR) not in sys.path:
    sys.path.insert(0, str(_TESTS_DIR))

import test_btb  # noqa: E402
import test_dfa_equivalence  # noqa: E402
import test_one_bit  # noqa: E402
import test_static  # noqa: E402
import test_stats  # noqa: E402
import test_two_bit  # noqa: E402


def _wrap(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def _register_module(suite: Suite, mod: ModuleType) -> None:
    mod_label = mod.__name__
    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):

                    def _call(
                        cls: type[Any] = obj, method_name: str = name
                    ) -> None:
                        getattr(cls(), method_name)()

                    suite.add(f"{mod_label}/{obj.__name__}.{name}", _wrap(_call))


def build_suite() -> Suite:
    """Collect all branch-predictor tests into one deterministic Suite."""
    suite = Suite()
    for mod in (
        test_btb,
        test_dfa_equivalence,
        test_one_bit,
        test_static,
        test_stats,
        test_two_bit,
    ):
        _register_module(suite, mod)
    return suite


if __name__ == "__main__":
    raise SystemExit(run_main(build_suite()))
