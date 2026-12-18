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

And lowering checks every token again itself (defence in depth; the PG-3 security
review). Program text is where a token that slipped past the verifier would become an
injection, so each token is checked against its slot's whitelist just before it is
written: atoms for the document, types, task relations and units; ``n<k>``/``e<k>`` for
ids; the closed enums for polarity, modality, origin and IR relations; a decimal string for
a magnitude or count. A failure raises ``ValueError`` naming the slot. On a graph that
passed ``verify`` none can fail, so the output is unchanged. The Rust crate does the same.

Magnitudes are written exactly as the document wrote them (``0.040`` stays ``0.040``).
How the engine compares them is ADJ-CONSTRAINTS' business.
"""

from __future__ import annotations

import pg as P
from verify import Verified


def _token(ok: bool, name, what: str, expected: str):
    if not ok:
        raise ValueError(f"{what} {name!r} is not {expected}")
    return name


def atom(name: str, what: str = "atom") -> str:
    return _token(isinstance(name, str) and bool(P.WORD.fullmatch(name)), name, what, "a lowercase Adj-Lang atom")


def node_id(ident: str, what: str = "node id") -> str:
    return _token(isinstance(ident, str) and bool(P.NODE_ID.fullmatch(ident)), ident, what, "a node id n<k>")


def _edge_id(ident: str) -> str:
    return _token(isinstance(ident, str) and bool(P.EDGE_ID.fullmatch(ident)), ident, "edge id", "an edge id e<k>")


def _enum_atom(name: str, allowed, what: str) -> str:
    """A closed-enum name (``RuledOut``) as its snake_case atom (``ruled_out``)."""
    _token(name in allowed, name, what, "in its closed PG enum")
    return atom(P._snake(name), what)


def _origin(o: str) -> str:
    return _token(o in P.ORIGINS, o, "origin", "a PG origin")


def _decimal(s: str) -> str:
    return _token(isinstance(s, str) and bool(P.DECIMAL.fullmatch(s)), s, "magnitude", "an exact decimal")


def lower_polarity(p: str) -> str:
    return _enum_atom(p, P.POLARITIES, "polarity")


def lower_rel(rel: str) -> str:
    """IR relations become snake_case atoms (``SameAs`` -> ``same_as``); task relations
    are already snake_case and must be atoms. Schema construction forbids a task
    relation that would collide with a lowered IR name."""
    return _enum_atom(rel, P.IR_RELATIONS, "relation") if rel in P.IR_RELATIONS else atom(rel, "relation")


def lower_value(v: dict) -> str:
    if v["t"] == "quantity":
        return f"quantity({_decimal(v['mag'])}, {atom(v['unit'], 'unit')})"
    if v["t"] == "date":
        return f"date({int(v['y'])}, {int(v['m'])}, {int(v['d'])})"
    return f"duration({_decimal(v['n'])}, {atom(v['unit'], 'unit')})"


def lower(v: Verified, doc_atom: str) -> list[str]:
    """The ``relate`` lines for one verified graph, in canonical node then edge order."""
    if not isinstance(v, Verified):
        raise TypeError("lower() takes a Verified graph; run verify() first")
    d = atom(doc_atom, "document atom")
    g = v.graph
    for n in g.nodes:                        # ids first: a checked id has a number, so the
        node_id(n.id)                        # canonical sorts below cannot fail
    for e in g.edges:
        _edge_id(e.id)
    lines = []
    for n in sorted(g.nodes, key=P.Node.sort_key):
        nid = node_id(n.id)
        lines.append(f"relate node({d}, {nid}, {atom(n.type, 'node type')}, {lower_polarity(n.polarity)}, "
                     f"{_enum_atom(n.modality, P.MODALITIES, 'modality')}, {_origin(n.origin)})")
        if n.value is not None:
            lines.append(f"relate value({d}, {nid}, {lower_value(n.value)})")
    for e in sorted(g.edges, key=lambda e: P.id_number(e.id)):
        lines.append(f"relate edge({d}, {_edge_id(e.id)}, {lower_rel(e.rel)}, {node_id(e.src, 'edge endpoint')}, "
                     f"{node_id(e.dst, 'edge endpoint')}, {_origin(e.origin)})")
    return lines


def cite(v: Verified, ids) -> dict[str, list[list[int]]]:
    """Ids from a derivation -> their byte spans (a node's spans, an edge's cue spans)."""
    spans = {n.id: [list(s) for s in n.spans] for n in v.graph.nodes}
    spans.update({e.id: [list(s) for s in e.cue_spans] for e in v.graph.edges})
    return {i: spans[i] for i in ids}
