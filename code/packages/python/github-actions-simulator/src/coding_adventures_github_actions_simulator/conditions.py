"""The ``if:`` texts a proof may rest on, and what each one means.

The expression evaluator in :mod:`.expressions` is a model of a small part of
GitHub's language, and a model can disagree with GitHub in ways nobody has
thought of yet: whether text around ``${{ }}`` counts, how tightly ``!`` binds,
what is trimmed.  A proof must not depend on getting that right.  So there is a
short list of exact texts, taken from the deploy workflows, each with its
meaning written out by hand.  A condition that is not on the list makes the
workflow unresolved; the evaluator still runs it in simulations, where a
surprise can produce a false alarm but never a proof.

The one normalisation is GitHub's own: ``${{ x }}``, with nothing at all
outside the braces, means ``x``.
"""

from __future__ import annotations

from .expressions import Node

_REF: Node = ("eq", ("ref",), ("str", "refs/heads/main"))
_NOT_PR: Node = ("ne", ("event",), ("str", "pull_request"))


def _call(name: str) -> Node:
    return ("call", name)


SHAPES: dict[str, Node] = {
    "github.ref == 'refs/heads/main'": _REF,
    "github.event_name == 'push' && github.ref == 'refs/heads/main'": (
        "and",
        ("eq", ("event",), ("str", "push")),
        _REF,
    ),
    "github.event_name != 'pull_request' && github.ref == 'refs/heads/main'": (
        "and",
        _NOT_PR,
        _REF,
    ),
    "github.event_name != 'pull_request'": _NOT_PR,
    # The re-run guards: a string or a number on the right.
    "github.run_attempt != '1'": ("ne", ("attempt",), ("str", "1")),
    "github.run_attempt != 1": ("ne", ("attempt",), ("num", 1)),
    "success()": _call("success"),
    "failure()": _call("failure"),
    "always()": _call("always"),
    "cancelled()": _call("cancelled"),
    "!cancelled()": ("not", _call("cancelled")),
    "false": ("bool", False),
}


def shape_of(raw: object) -> Node | None:
    """The meaning of a raw YAML ``if:`` value, or ``None`` if it is unlisted.

    Nothing is trimmed, lower-cased or otherwise tidied: each of those is a
    way for this reader and GitHub to disagree.
    """
    if raw is False:
        return SHAPES["false"]
    if not isinstance(raw, str):
        return None
    if raw.startswith("${{") and raw.endswith("}}"):
        raw = raw[3:-2].removeprefix(" ").removesuffix(" ")
    return SHAPES.get(raw)
