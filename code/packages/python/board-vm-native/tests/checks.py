"""``check``: an assertion that ``python -O`` cannot take away.

These suites are run as plain programs by the package BUILD, not by a test
runner that rewrites assertions.  ``python -O`` and ``PYTHONOPTIMIZE`` delete
every ``assert`` statement, so a suite written with them passes while checking
nothing (issue #24273).  ``check`` is an ordinary call, which is never deleted.
``check_controls.py`` holds the suites to it.
"""

from __future__ import annotations


def check(condition: object, message: object = None) -> None:
    """Raise ``AssertionError`` unless ``condition`` is true.

    ``message`` is evaluated whether or not the check holds, unlike the second
    half of an ``assert``, so it must be safe to build either way.
    """
    if not condition:
        raise AssertionError(*([] if message is None else [message]))
