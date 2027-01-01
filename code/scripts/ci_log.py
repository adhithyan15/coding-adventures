"""Writing untrusted text into a GitHub Actions log safely.

Shared by the two Pages publishers, ``deploy_gh_pages.py`` and
``deploy_forme_pages.py``. It needs nothing but the standard library.
"""

from __future__ import annotations


def log_value(value: object) -> str:
    """``value`` as it may safely appear in a log line or an error message.

    GitHub Actions reads commands out of the log: ``::name::`` at the start of a
    line, and the older ``##[name]``, which may be honoured in the middle of
    one. Text from the branch, the build or another program could hold either.

    ``repr`` puts the value on one line, because it escapes every character that
    ends one (``\\n``, ``\\r``, ``\\x85``, ``\\u2028`` and the rest). It leaves
    ``##[`` alone, so one character of that, and of ``::``, is written as an
    escape too::

        ##[add-mask]  ->  '##\\x5badd-mask]'
        ::error::     ->  ':\\x3aerror:\\x3a'
    """
    return repr(value).replace("##[", "##\\x5b").replace("::", ":\\x3a")
