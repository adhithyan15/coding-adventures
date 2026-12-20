"""compare.py -- the comparison stage (README 6.4a): ``cmp(C, Q, L, R)`` facts.

The rulebook needs "troponin above the upper limit of normal". The extractor never
compares (ADJ-PROVENANCE-GRAPH 3.4), and Adj-Lang rule bodies cannot compare numbers yet
(issue #21937). So this stage does the one comparison the rules need, and nothing else:

    for each  limit_of  edge  L ──▶ Q   (L a reference_limit, Q a result_value)
        if unit(L) == unit(Q):   R = gt | eq | lt   comparing value(Q) with value(L)
        else:                    no fact (refused; mg/dL is never compared with ng/mL)

Arithmetic is exact: magnitudes are decimal strings (``"0.040"``) read with
``decimal.Decimal``. No float ever touches a troponin value, so ``0.04`` and ``0.040``
compare equal, and ``0.0401`` is greater than ``0.04``.

The facts are written as Adj-Lang ``relate cmp(...)`` lines by ``lower_cmp``. Each fact is
named in any derivation that uses it, so a reader sees that the comparison came from this
stage.
"""

from __future__ import annotations

from decimal import Decimal

import pg as P
from lower import atom, node_id
from verify import Verified


def compare(v: Verified) -> list[tuple[str, str, str]]:
    """``(Q, L, R)`` for each comparable ``limit_of`` edge of a verified graph, in edge
    order."""
    if not isinstance(v, Verified):
        raise TypeError("compare() takes a Verified graph")
    nodes = {n.id: n for n in v.graph.nodes}
    out = []
    for e in sorted(v.graph.edges, key=lambda e: P.id_number(e.id)):
        if e.rel != "limit_of":
            continue
        lim, res = nodes[e.src].value, nodes[e.dst].value
        if lim is None or res is None or lim["t"] != "quantity" or res["t"] != "quantity":
            continue
        if lim["unit"] != res["unit"]:
            continue
        a, b = Decimal(res["mag"]), Decimal(lim["mag"])
        out.append((e.dst, e.src, "gt" if a > b else "eq" if a == b else "lt"))
    return out


def lower_cmp(doc_atom: str, facts) -> list[str]:
    """The ``relate cmp(...)`` lines. The document atom is checked as ``lower.lower``
    checks it: PG-1 spliced it into program text unchecked, so an atom such as
    ``c0), evil(x`` would have written a second fact (found while porting to Rust, PG-3)."""
    d = atom(doc_atom, "document atom")
    # The ids are checked again, as ``lower`` checks its tokens (PG-3 security review):
    # program text never relies on the verifier alone. (In Rust the relation is an enum.)
    lines = []
    for q, lim, r in facts:
        if r not in ("gt", "eq", "lt"):
            raise ValueError(f"comparison {r!r} is not gt, eq or lt")
        lines.append(f"relate cmp({d}, {node_id(q, 'result id')}, {node_id(lim, 'limit id')}, {r})")
    return lines
