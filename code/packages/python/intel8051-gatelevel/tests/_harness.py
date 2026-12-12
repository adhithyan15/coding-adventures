"""Shared test-bootstrap helpers for intel8051-gatelevel."""

from __future__ import annotations

import inspect
import re
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from types import ModuleType
from typing import Any

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite


@contextmanager
def raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    match: str | None = None,
) -> Iterator[None]:
    """Assert that the block raises ``exc_type`` (optionally matching regex)."""
    try:
        yield
    except exc_type as exc:
        if match is not None and not re.search(match, str(exc)):
            raise AssertionError(
                f"Pattern {match!r} did not match {str(exc)!r}"
            ) from exc
        return
    raise AssertionError(f"Expected {exc_type} to be raised")


def wrap_test(fn: Callable[[], None]) -> Callable[[Ctx], HarnessVerdict]:
    """Adapt a plain assertion test function to a ``Suite`` callback."""

    def _run(_ctx: Ctx) -> HarnessVerdict:
        try:
            fn()
        except AssertionError as exc:
            return HarnessVerdict.fail("not-deep-equal", str(exc) or "assertion failed")
        return PASS

    return _run


def register_module(suite: Suite, mod: ModuleType) -> None:
    """Register every ``Test*`` method and ``test_*`` function defined in ``mod``."""
    mod_label = mod.__name__
    sim_factory = getattr(mod, "sim", None)
    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):
                    needs_sim = "sim" in inspect.signature(member).parameters

                    def _call(
                        cls: type[Any] = obj,
                        method_name: str = name,
                        use_sim: bool = needs_sim,
                    ) -> None:
                        inst = cls()
                        setup = getattr(inst, "setup_method", None)
                        if callable(setup):
                            setup()
                        try:
                            method = getattr(inst, method_name)
                            if use_sim and callable(sim_factory):
                                method(sim_factory())
                            else:
                                method()
                        finally:
                            teardown = getattr(inst, "teardown_method", None)
                            if callable(teardown):
                                teardown()

                    suite.add(f"{mod_label}/{obj.__name__}.{name}", wrap_test(_call))
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            suite.add(f"{mod_label}/{attr_name}", wrap_test(obj))
