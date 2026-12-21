"""Per-test scratch directory + patcher for the analyzer tests (stdlib only).

Several analyzer tests were written with two injected helpers: a scratch
directory (``tmp_path``) and a patcher (``monkeypatch``).  The shared
``coding_adventures_test_bootstrap`` harness deliberately does not provide a
temporary-directory fixture (that is filesystem authority), so this tiny module
supplies it where the authority is visible and reviewable:

* every scratch directory is created with ``tempfile.TemporaryDirectory`` under
  the operating-system temp area and removed when the test ends -- tests never
  write anywhere else;
* patches made through the harness ``MonkeyPatch`` are undone BEFORE the
  directory is removed, because several tests patch ``pathlib.Path`` methods
  that the cleanup would otherwise trip over;
* ``stdout`` / ``stderr`` are captured for the duration of the test so CLI
  output cannot corrupt the TAP stream.

``@scratch`` keeps the original test signature (``tmp_path`` / ``monkeypatch``
parameters) for readability but exposes a zero-argument callable, which is what
``register_namespace`` requires.
"""

from __future__ import annotations

import contextlib
import functools
import inspect
import io
import tempfile
from collections.abc import Callable
from pathlib import Path
from typing import Any

from coding_adventures_test_bootstrap import MonkeyPatch


def scratch(fn: Callable[..., None]) -> Callable[[], None]:
    """Run ``fn`` with the ``tmp_path`` / ``monkeypatch`` arguments it declares."""
    params = inspect.signature(fn).parameters
    unknown = set(params) - {"tmp_path", "monkeypatch"}
    if unknown:
        raise TypeError(f"{fn.__name__}: unsupported test parameters {sorted(unknown)}")

    @functools.wraps(fn)
    def run() -> None:
        captured = io.StringIO()
        with contextlib.ExitStack() as stack:
            kwargs: dict[str, Any] = {}
            if "tmp_path" in params:
                tmp = stack.enter_context(
                    tempfile.TemporaryDirectory(prefix="ca-test-")
                )
                kwargs["tmp_path"] = Path(tmp).resolve()
            if "monkeypatch" in params:
                patcher = MonkeyPatch()
                stack.callback(patcher.undo)  # runs before the directory cleanup
                kwargs["monkeypatch"] = patcher
            stack.enter_context(contextlib.redirect_stdout(captured))
            stack.enter_context(contextlib.redirect_stderr(captured))
            fn(**kwargs)

    # Hide the wrapped signature so the harness sees a plain zero-argument test.
    del run.__wrapped__
    run.__signature__ = inspect.Signature()  # type: ignore[attr-defined]
    return run
