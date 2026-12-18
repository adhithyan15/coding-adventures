"""lower.py -- a verified graph becomes Adj-Lang ground facts (ADJ-PROVENANCE-GRAPH 6.1).

    node(Doc, Id, Type, Polarity, Modality, Origin).
    value(Doc, Id, quantity(Mag, Unit)).         % or date(Y, M, D), duration(N, Unit)
    edge(Doc, EdgeId, Rel, From, To, Origin).

For example, the troponin graph in pg.py lowers to::

    relate node(c7, n2, troponin_test, affirmed, present, extracted)
    relate node(c7, n3, troponin_value, affirmed, present, extracted)
    relate value(c7, n3, quantity(0.04, ng_per_ml))
    relate edge(c7, e4, result_of, n2, n3, extracted)

Spans stay with the reader. Ids are the key back to them (``cite``), as in ADJ109's
rulebook: a derivation names node and edge ids, and ``cite`` turns those into byte
spans, so every leaf of an explanation is a cited span or a marked ``inferred`` edge.

Why this is safe to splice into a program
-----------------------------------------
Every token written here has already passed a whitelist: ids match ``n<k>``/``e<k>``,
types and relations are schema words (``[a-z][a-z0-9_]*``), enums are closed, and a
magnitude is a decimal string (pg.DECIMAL). ``lower`` accepts only a ``Verified``
graph, so no text from the document or from an untrusted graph producer can reach the
program text as anything but one of those tokens. The ``Doc`` atom is checked too.

Magnitudes are written exactly as the document wrote them (``0.040`` stays ``0.040``).
How the engine compares them is ADJ-CONSTRAINTS' business.
"""

from __future__ import annotations

import pg as P
from verify import Verified


def atom(name: str, what: str = "atom") -> str:
    if not P.WORD.fullmatch(name):
        raise ValueError(f"{what} {name!r} is not a lowercase Adj-Lang atom")
    return name


def lower_polarity(p: str) -> str:
    return P._snake(p)


def lower_rel(rel: str) -> str:
    """IR relations become snake_case atoms (``SameAs`` -> ``same_as``); task relations
    are already snake_case. Schema construction forbids a task relation that would
    collide with a lowered IR name."""
    return P._snake(rel) if rel in P.IR_RELATIONS else rel


def lower_value(v: dict) -> str:
    if v["t"] == "quantity":
        return f"quantity({v['mag']}, {atom(v['unit'], 'unit')})"
    if v["t"] == "date":
        return f"date({int(v['y'])}, {int(v['m'])}, {int(v['d'])})"
    return f"duration({v['n']}, {atom(v['unit'], 'unit')})"


def lower(v: Verified, doc_atom: str) -> list[str]:
    """The ``relate`` lines for one verified graph, in canonical node then edge order."""
    if not isinstance(v, Verified):
        raise TypeError("lower() takes a Verified graph; run verify() first")
    d = atom(doc_atom, "document atom")
    g = v.graph
    lines = []
    for n in sorted(g.nodes, key=P.Node.sort_key):
        lines.append(f"relate node({d}, {n.id}, {n.type}, {lower_polarity(n.polarity)}, "
                     f"{P._snake(n.modality)}, {n.origin})")
        if n.value is not None:
            lines.append(f"relate value({d}, {n.id}, {lower_value(n.value)})")
    for e in sorted(g.edges, key=lambda e: P.id_number(e.id)):
        lines.append(f"relate edge({d}, {e.id}, {lower_rel(e.rel)}, {e.src}, {e.dst}, {e.origin})")
    return lines


def cite(v: Verified, ids) -> dict[str, list[list[int]]]:
    """Ids from a derivation -> their byte spans (a node's spans, an edge's cue spans)."""
    spans = {n.id: [list(s) for s in n.spans] for n in v.graph.nodes}
    spans.update({e.id: [list(s) for s in e.cue_spans] for e in v.graph.edges})
    return {i: spans[i] for i in ids}
