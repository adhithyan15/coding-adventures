"""Small standard-library test helpers (no third-party test framework needed).

The old suite leaned on ``pytest.raises``.  This module provides the same
contract in a few lines of standard library so the tests can run on the
zero-dependency ``coding_adventures_test_bootstrap`` harness.
"""

from __future__ import annotations

import re
from collections.abc import Iterator
from contextlib import contextmanager


@contextmanager
def raises(
    exc_type: type[BaseException] | tuple[type[BaseException], ...],
    match: str | None = None,
) -> Iterator[None]:
    """Assert that the enclosed block raises ``exc_type``.

    ``match`` has ``pytest.raises`` semantics: it is a regular expression that
    must be found (``re.search``) in ``str(exception)``.  An exception of any
    other type propagates unchanged, exactly as it would under pytest.
    """
    try:
        yield
    except exc_type as exc:
        if match is not None and re.search(match, str(exc)) is None:
            raise AssertionError(
                f"exception message {str(exc)!r} does not match {match!r}"
            ) from exc
        return
    names = (
        " or ".join(t.__name__ for t in exc_type)
        if isinstance(exc_type, tuple)
        else exc_type.__name__
    )
    raise AssertionError(f"expected {names} to be raised")
