"""Shared test-bootstrap helpers for ml-framework-tf."""

from __future__ import annotations

import inspect
import io
import re
from contextlib import contextmanager, redirect_stderr, redirect_stdout
from typing import TYPE_CHECKING, Any, NamedTuple

from coding_adventures_test_bootstrap import PASS, Ctx, HarnessVerdict, Suite

if TYPE_CHECKING:
    from collections.abc import Callable, Iterator


class CapturedOutput(NamedTuple):
    """Output tuple returned by ``Capsys.readouterr()``."""

    out: str
    err: str


class Capsys:
    """Minimal stdout/stderr capture helper replacing pytest's ``capsys``."""

    def __init__(self, out_buf: io.StringIO, err_buf: io.StringIO) -> None:
        self._out = out_buf
        self._err = err_buf

    def readouterr(self) -> CapturedOutput:
        """Return captured stdout and stderr since the last call and clear buffers."""
        out_val = self._out.getvalue()
        err_val = self._err.getvalue()
        self._out.seek(0)
        self._out.truncate(0)
        self._err.seek(0)
        self._err.truncate(0)
        return CapturedOutput(out=out_val, err=err_val)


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


def register_module(suite: Suite, mod: Any) -> None:
    """Register every ``Test*`` method and ``test_*`` function defined in ``mod``."""
    mod_label = mod.__name__
    for attr_name, obj in mod.__dict__.items():
        if (
            attr_name.startswith("Test")
            and isinstance(obj, type)
            and obj.__module__ == mod.__name__
        ):
            for name, member in obj.__dict__.items():
                if name.startswith("test_") and callable(member):
                    params = [
                        p
                        for p in inspect.signature(member).parameters
                        if p != "self"
                    ]

                    def _call(
                        cls: type[Any] = obj,
                        method_name: str = name,
                        param_names: list[str] = params,
                    ) -> None:
                        inst = cls()
                        setup = getattr(inst, "setup_method", None)
                        teardown = getattr(inst, "teardown_method", None)
                        if callable(setup):
                            setup()
                        out_buf = io.StringIO()
                        err_buf = io.StringIO()
                        kwargs: dict[str, Any] = {}
                        if "capsys" in param_names:
                            kwargs["capsys"] = Capsys(out_buf, err_buf)
                        try:
                            with redirect_stdout(out_buf), redirect_stderr(err_buf):
                                getattr(inst, method_name)(**kwargs)
                        finally:
                            if callable(teardown):
                                teardown()

                    suite.add(f"{mod_label}/{obj.__name__}.{name}", wrap_test(_call))
        elif (
            attr_name.startswith("test_")
            and callable(obj)
            and getattr(obj, "__module__", None) == mod.__name__
        ):
            suite.add(f"{mod_label}/{attr_name}", wrap_test(obj))
