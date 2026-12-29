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


# Every entry occurs in a workflow this repository deploys with; the test that
# loads those workflows fails on one that does not.  A shape nobody uses would
# be proof surface that nothing exercises.
SHAPES: dict[str, Node] = {
    "github.ref == 'refs/heads/main'": _REF,
    "github.event_name != 'pull_request' && github.ref == 'refs/heads/main'": (
        "and",
        _NOT_PR,
        _REF,
    ),
    # The re-run guard.
    "github.run_attempt != '1'": ("ne", ("attempt",), ("str", "1")),
}


def shape_of(raw: object) -> Node | None:
    """The meaning of a raw YAML ``if:`` value, or ``None`` if it is unlisted.

    Nothing is trimmed, lower-cased or otherwise tidied: each of those is a
    way for this reader and GitHub to disagree.
    """
    if not isinstance(raw, str):
        return None
    if raw.startswith("${{") and raw.endswith("}}"):
        raw = raw[3:-2].removeprefix(" ").removesuffix(" ")
    return SHAPES.get(raw)
