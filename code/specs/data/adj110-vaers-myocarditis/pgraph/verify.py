"""verify.py -- the fail-closed verifier, checks V0-V10 (ADJ-PROVENANCE-GRAPH 4).

A graph is rejected, and nothing downstream runs on it, unless every check passes.
Graphs from LLM arms and teacher models are untrusted and pass the same checks as the
extractor's own.

    check  what it proves
    -----  -----------------------------------------------------------------------
    V0     the graph is about *this* document: doc_sha256 and doc_len match D
    V1     every span is inside D, non-empty, and on UTF-8 character boundaries
    V2     Fact / Quantity / TimeRef spans start and end on word boundaries
    V3     ids are unique and every edge endpoint exists
    V4     Contains is one tree rooted at the Document; children lie inside parents
    V5     every type, rel, enum and endpoint-type pair is in the task schema
    V6     extracted edges cite cue bytes; inferred edges cite none
    V7     re-reading each value node's bytes gives its recorded value
    V8     limits (size and depth before parsing; counts and lengths) -- pg.loads
    V9     bytes covered by no mention: *reported*, never a gate
    V10    the input is byte-for-byte canonical; its sha256 is the graph's digest

``verify`` collects every failure rather than stopping at the first, so a report on a
bad graph says everything that is wrong with it. ``Verified`` exists only for a graph
that passed; ``lower.py`` accepts nothing else, so an unverified graph cannot reach
the rulebook by accident.

Host services: none. The document bytes and the PG-JSON bytes are arguments; the value
reader and the schema are injected.
"""

from __future__ import annotations

import hashlib
from collections.abc import Callable
from dataclasses import dataclass

import pg as P
import values as VAL

ValueReader = Callable[[str, bytes], dict | None]


def is_word_byte(b: int) -> bool:
    """ASCII letters and digits, and every byte of a non-ASCII character (ADJ109's rule)."""
    return b >= 0x80 or 0x30 <= b <= 0x39 or 0x41 <= b <= 0x5A or 0x61 <= b <= 0x7A


def _continuation(doc: bytes, i: int) -> bool:
    """True when offset ``i`` falls inside a multi-byte UTF-8 character."""
    return i < len(doc) and 0x80 <= doc[i] <= 0xBF


def on_word_boundaries(doc: bytes, s: int, e: int) -> bool:
    """A span is whole words when no word continues across either edge:

        doc "chest pain"   span [0, 5) "chest"   -> True
        doc "chest pain"   span [1, 5) "hest"    -> False (the 'c' before is a word byte)
        doc "chest pain"   span [6, 9) "pai"     -> False (the 'n' after is a word byte)
    """
    left = s == 0 or not (is_word_byte(doc[s - 1]) and is_word_byte(doc[s]))
    right = e == len(doc) or not (is_word_byte(doc[e - 1]) and is_word_byte(doc[e]))
    return left and right


@dataclass(frozen=True)
class Failure:
    check: str
    message: str


@dataclass(frozen=True)
class Verified:
    """A graph that passed V0-V10, with its digest and the V9 measure."""

    graph: P.Graph
    digest: str
    unaccounted_bytes: int
    schema_name: str


@dataclass(frozen=True)
class Report:
    ok: bool
    failures: tuple[Failure, ...]
    verified: Verified | None
    unaccounted_bytes: int | None = None

    def checks_failed(self) -> set[str]:
        return {f.check for f in self.failures}


def _span_ok(doc: bytes, s: int, e: int) -> bool:
    return 0 <= s < e <= len(doc) and not _continuation(doc, s) and not _continuation(doc, e)


def _inside(child: tuple[int, int], parent_spans) -> bool:
    return any(ps <= child[0] and child[1] <= pe for ps, pe in parent_spans)


def check_graph(g: P.Graph, doc: bytes, schema: P.Schema, read_value: ValueReader) -> tuple[list[Failure], int]:
    """V0-V7 and V9 on a parsed graph. Returns the failures and the V9 measure."""
    f: list[Failure] = []

    def fail(check: str, msg: str) -> None:
        f.append(Failure(check, msg))

    # V0: bound to its document.
    if g.doc_sha256 != hashlib.sha256(doc).hexdigest() or g.doc_len != len(doc):
        fail("V0", "doc_sha256 / doc_len do not match the document")

    # V3: ids and endpoints (first, because later checks look nodes up by id).
    nodes: dict[str, P.Node] = {}
    for n in g.nodes:
        if not P.NODE_ID.fullmatch(n.id):
            fail("V3", f"bad node id {n.id!r}")
        elif n.id in nodes:
            fail("V3", f"duplicate node id {n.id}")
        else:
            nodes[n.id] = n
    edge_ids: set[str] = set()
    for e in g.edges:
        if not P.EDGE_ID.fullmatch(e.id):
            fail("V3", f"bad edge id {e.id!r}")
        elif e.id in edge_ids:
            fail("V3", f"duplicate edge id {e.id}")
        edge_ids.add(e.id)
        for end in (e.src, e.dst):
            if end not in nodes:
                fail("V3", f"edge {e.id}: endpoint {end!r} does not exist")

    # V1: every span (node spans and cue spans) inside D and on character boundaries.
    for n in g.nodes:
        for s, e in n.spans:
            if not _span_ok(doc, s, e):
                fail("V1", f"node {n.id}: span [{s}, {e}) is outside D, empty or splits a character")
    for ed in g.edges:
        for s, e in ed.cue_spans:
            if not _span_ok(doc, s, e):
                fail("V1", f"edge {ed.id}: cue span [{s}, {e}) is outside D, empty or splits a character")

    # V2: typed mentions are whole words.
    for n in g.nodes:
        if n.kind in P.WORD_KINDS:
            for s, e in n.spans:
                if _span_ok(doc, s, e) and not on_word_boundaries(doc, s, e):
                    fail("V2", f"node {n.id}: span [{s}, {e}) cuts a word")

    # V5: vocabulary, enums and the relation schema.
    for n in g.nodes:
        if n.kind not in P.KINDS:
            fail("V5", f"node {n.id}: kind {n.kind!r} is not an IR NodeKind")
        elif n.type not in schema.types.get(n.kind, ()):
            fail("V5", f"node {n.id}: type {n.type!r} is not in {schema.name}'s {n.kind} vocabulary")
        if n.polarity not in P.POLARITIES or n.modality not in P.MODALITIES or n.origin not in P.ORIGINS:
            fail("V5", f"node {n.id}: polarity, modality or origin outside its enum")
    for e in g.edges:
        if e.polarity not in P.POLARITIES or e.modality not in P.MODALITIES or e.origin not in P.ORIGINS:
            fail("V5", f"edge {e.id}: polarity, modality or origin outside its enum")
        if e.rel == "Contains" or e.src not in nodes or e.dst not in nodes:
            continue
        pairs = schema.rels.get(e.rel)
        if pairs is None:
            fail("V5", f"edge {e.id}: relation {e.rel!r} is not in {schema.name}")
        elif (nodes[e.src].type, nodes[e.dst].type) not in pairs:
            fail("V5", f"edge {e.id}: {e.rel} is not allowed from {nodes[e.src].type} to {nodes[e.dst].type}")
    for group in schema.functional:
        count: dict[str, int] = {}
        for e in g.edges:
            if e.rel in group:
                count[e.src] = count.get(e.src, 0) + 1
        for nid, c in sorted(count.items()):
            if c > 1:
                fail("V5", f"node {nid}: {c} edges from the single-valued group {sorted(group)}")

    # V4: the Contains tree.
    docs = [n for n in g.nodes if n.kind == "Document"]
    if len(docs) != 1:
        fail("V4", f"{len(docs)} Document nodes; exactly one is required")
    parent: dict[str, str] = {}
    for e in g.edges:
        if e.rel != "Contains" or e.src not in nodes or e.dst not in nodes:
            continue
        if e.origin != "structural":
            fail("V4", f"edge {e.id}: Contains edges are structural")
        if e.dst in parent:
            fail("V4", f"node {e.dst} has two Contains parents")
            continue
        parent[e.dst] = e.src
        pk, ck = nodes[e.src].kind, nodes[e.dst].kind
        allowed = {"Document": {"Sentence", "Entity", "Discarded"}, "Sentence": P.MENTION_KINDS}.get(pk, set())
        if ck not in allowed:
            fail("V4", f"edge {e.id}: a {pk} cannot contain a {ck}")
    for n in g.nodes:
        if n.kind == "Document":
            if n.spans:
                fail("V4", f"node {n.id}: the Document node has no spans (it is all of D)")
            if n.id in parent:
                fail("V4", f"node {n.id}: the Document node has a parent")
            continue
        if not n.spans and n.kind != "Entity":
            fail("V4", f"node {n.id}: only Document and synthesized Entity nodes may have no spans")
        if n.id not in parent:
            fail("V4", f"node {n.id} is not in the Contains tree")
            continue
        seen = {n.id}
        cur = parent[n.id]
        while cur in parent and cur not in seen:
            seen.add(cur)
            cur = parent[cur]
        if cur in seen or nodes[cur].kind != "Document":
            fail("V4", f"node {n.id}: its Contains chain does not reach the Document")
        p = nodes[parent[n.id]]
        if not n.spans and p.kind != "Document":
            fail("V4", f"node {n.id}: a span-less node must hang directly off the Document")
        if p.kind != "Document":
            for s in n.spans:
                if not _inside(s, p.spans):
                    fail("V4", f"node {n.id}: span {list(s)} is not inside its parent {p.id}")

    # V6: edge origins against cue spans.
    for e in g.edges:
        if e.origin == "extracted" and not e.cue_spans:
            fail("V6", f"edge {e.id}: extracted but cites no cue bytes")
        if e.origin == "inferred" and e.cue_spans:
            fail("V6", f"edge {e.id}: inferred but cites cue bytes")

    # V7: values re-read from their bytes.
    for n in g.nodes:
        if n.kind in P.VALUE_KINDS:
            if len(n.spans) != 1 or n.value is None:
                fail("V7", f"node {n.id}: a value node has one span and a value")
            elif _span_ok(doc, *n.spans[0]):
                s, e = n.spans[0]
                if read_value(n.kind, doc[s:e]) != n.value:
                    fail("V7", f"node {n.id}: re-reading its span does not give its value")
        elif n.value is not None:
            fail("V7", f"node {n.id}: only Quantity and TimeRef nodes carry values")

    # V9: bytes no mention accounts for (a measure, not a gate).
    covered = bytearray(len(doc))
    for n in g.nodes:
        if n.kind in P.MENTION_KINDS:
            for s, e in n.spans:
                if 0 <= s < e <= len(doc):
                    covered[s:e] = b"\x01" * (e - s)
    return f, len(doc) - sum(covered)


def verify(raw: bytes, doc: bytes, schema: P.Schema, *, limits: P.Limits = P.Limits(),
           read_value: ValueReader = VAL.read_value) -> Report:
    """Verify PG-JSON bytes ``raw`` against document ``doc``. Fail-closed: any failure
    leaves ``verified`` as ``None``."""
    if len(doc) > limits.max_doc:
        return Report(False, (Failure("V8", f"document over {limits.max_doc} bytes"),), None)
    try:
        g = P.loads(raw, limits)
    except P.PGError as e:
        return Report(False, (Failure(e.check, e.message),), None)
    failures, unaccounted = check_graph(g, doc, schema, read_value)
    try:
        canonical = P.dumps(g)
    except (TypeError, ValueError):          # cannot happen after loads; fail closed anyway
        canonical = b""
    if canonical != bytes(raw):
        failures.append(Failure("V10", "the input is not the canonical serialization of its graph"))
    if failures:
        return Report(False, tuple(failures), None, unaccounted)
    return Report(True, (), Verified(g, P.digest(canonical), unaccounted, schema.name), unaccounted)
