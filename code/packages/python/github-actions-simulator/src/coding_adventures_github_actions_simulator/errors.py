"""The two ways this library says "no".

A *typed* error matters here: the fuzz tests feed the loader and the parser
garbage and accept exactly these (or a clean result), never a stray
``KeyError`` or ``RecursionError``.
"""


class WorkflowError(ValueError):
    """The text is not a workflow this library can load at all."""


class Unresolved(Exception):
    """Valid input whose meaning the model cannot decide.

    It is deliberately not a subclass of ``ValueError``: code that catches bad
    input must not swallow "I don't know" by accident, because "I don't know"
    has to reach the report as UNRESOLVED and never as a pass.
    """
