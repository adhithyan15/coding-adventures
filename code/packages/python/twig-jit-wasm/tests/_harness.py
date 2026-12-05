"""Shared test-bootstrap helpers for twig-jit-wasm."""

from __future__ import annotations

import inspect
from typing import TYPE_CHECKING, Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

if TYPE_CHECKING:
    from collections.abc import Callable


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def register_module(
    suite: Suite,
    mod: Any,
    *,
    fixtures: dict[str, Callable[[], Any]] | None = None,
) -> None:
    """Register every ``Test*`` method and ``test_*`` function defined in ``mod``."""
    mod_label = mod.__name__
    fixture_map = fixtures or {}
    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):

                    def _call(cls: type[Any] = obj, method_name: str = name) -> None:
                        method = getattr(cls(), method_name)
                        params = inspect.signature(method).parameters
                        kwargs = {
                            pname: fixture_map[pname]()
                            for pname in params
                            if pname in fixture_map
                        }
                        method(**kwargs)

                    suite.add(f"{mod_label}/{obj.__name__}.{name}", wrap_test(_call))
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):

            def _call_fn(target: Callable[..., Any] = obj) -> None:
                params = inspect.signature(target).parameters
                kwargs = {
                    pname: fixture_map[pname]()
                    for pname in params
                    if pname in fixture_map
                }
                target(**kwargs)

            suite.add(f"{mod_label}/{attr_name}", wrap_test(_call_fn))
