"""Shared test-bootstrap helpers for hazard-detection."""

from __future__ import annotations

from types import ModuleType
from typing import TYPE_CHECKING, Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

if TYPE_CHECKING:
    from collections.abc import Callable


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test method to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def register_module(suite: Suite, mod: ModuleType) -> None:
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
                        inst = cls()
                        setup = getattr(inst, "setup_method", None)
                        if callable(setup):
                            setup()
                        try:
                            getattr(inst, method_name)()
                        finally:
                            teardown = getattr(inst, "teardown_method", None)
                            if callable(teardown):
                                teardown()

                    suite.add(f"{mod_label}/{obj.__name__}.{name}", wrap_test(_call))
