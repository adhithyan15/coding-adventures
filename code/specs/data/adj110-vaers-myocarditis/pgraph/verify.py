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
    V4     Contains is one tree rooted at the Document; children lie inside parents;
           Sections (PG-1.1) are used throughout or not at all and do not overlap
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

#: The longest value span V7 will read. The reader's patterns never match more than
#: about 34 bytes ("123456789012.123456789012 mg/dL"), so a longer span cannot be a
#: value, and refusing it first keeps a hostile graph from making V7 copy and decode
#: the whole document once per value node.
MAX_VALUE_SPAN = 64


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


#: The most failure messages kept per check (PG-3 security review). A hostile graph of
#: 20,000 nodes could otherwise fail several checks on every node; past the cap a check's
#: failures are counted and one summary message says how many were dropped. The set of
#: failed checks and the V9 measure stay exact. The Rust crate caps the same way.
MAX_MESSAGES_PER_CHECK = 64


def covered_bytes(spans) -> int:
    """Bytes in the union of ``spans``: sort, then merge overlaps. O(S log S) in the
    number of spans, whatever their lengths (painting a byte map per span would cost
    O(S x |D|) on a hostile graph of many long spans).

        spans                    union            covered
        -----------------------  ---------------  -------
        [0,4) [2,6) [8,9)        [0,6) [8,9)      7
    """
    total = 0
    end = -1
    for s, e in sorted(spans):
        if s >= end:
            total += e - s
            end = e
        elif e > end:
            total += e - end
            end = e
    return total


def reaches_document(nid: str, parent: dict[str, str], nodes: dict, memo: dict[str, bool]) -> bool:
    """Does following Contains parents from ``nid`` end at the Document node?

    Each node's answer is memoised, and a walk stops at the first node already answered,
    so checking every node costs O(N) in total, not O(N x depth): a hostile graph with
    one long chain of 20,000 nodes is still one pass. A walk that comes back to a node
    already on its own path has found a cycle: the whole path is answered False.
    """
    path: list[str] = []
    on_path: set[str] = set()
    cur = nid
    while True:
        if cur in memo:
            ok = memo[cur]
            break
        if cur in on_path:                       # a cycle
            ok = False
            break
        path.append(cur)
        on_path.add(cur)
        if cur not in parent:                    # a root: good only if it is the Document
            ok = nodes[cur].kind == "Document"
            break
        cur = parent[cur]
    for p in path:
        memo[p] = ok
    return ok


#: V4's containment table (PG-1.1 added the Section level): parent kind -> child kinds.
CONTAINS: dict[str, frozenset[str]] = {
    "Document": frozenset({"Section", "Sentence", "Entity", "Discarded"}),
    "Section": frozenset({"Sentence"}),
    "Sentence": P.MENTION_KINDS,
}


def overlapping_sections(nodes) -> list[tuple[int, int, int, int]]:
    """Section spans that overlap a span of another Section (V4, PG-1.1).

    Sections are the fields of one document, so no byte belongs to two of them. Every
    non-empty span of every Section node is sorted by ``(start, end, node index)`` and
    swept once, remembering the furthest end seen so far and the node it belongs to::

        Section spans (sorted)     furthest end so far    found
        -------------------------  ---------------------  ---------------------
        n1 [0, 10)                 10 (n1)
        n4 [12, 30)                30 (n4)                -       (12 >= 10)
        n7 [25, 40)                40 (n7)                n7 overlaps n4 (25 < 30)

    A span starting before that end, on a different node, overlaps it. The sweep finds
    at least one overlap whenever any exists (the first span, in sorted order, that
    overlaps an earlier span of another node is always reported), so the V4 verdict is
    exact; which pairs are named is a matter for the message only. O(S log S) in the
    number of Section spans. Two spans of the same Section may overlap each other: that
    is untidy but names no byte twice across fields. Each item is ``(i, j, start, end)``:
    the span ``[start, end)`` of ``nodes[j]`` overlaps a span of ``nodes[i]``. Node
    indices, not ids, tell nodes apart, so a duplicated id (V3) cannot hide an overlap.
    The Rust crate sweeps the same way.
    """
    spans = sorted((s, e, k) for k, n in enumerate(nodes) if n.kind == "Section" for s, e in n.spans if s < e)
    found: list[tuple[int, int, int, int]] = []
    end = owner = None
    for s, e, k in spans:
        if end is not None and s < end and k != owner:
            found.append((owner, k, s, e))
        if end is None or e > end:
            end, owner = e, k
    return found


def _span_ok(doc: bytes, s: int, e: int) -> bool:
    return 0 <= s < e <= len(doc) and not _continuation(doc, s) and not _continuation(doc, e)


def _inside(child: tuple[int, int], parent_spans) -> bool:
    return any(ps <= child[0] and child[1] <= pe for ps, pe in parent_spans)


def check_graph(g: P.Graph, doc: bytes, schema: P.Schema, read_value: ValueReader) -> tuple[list[Failure], int]:
    """V0-V7 and V9 on a parsed graph. Returns the failures and the V9 measure."""
    f: list[Failure] = []
    counts: dict[str, int] = {}

    def fail(check: str, msg: str) -> None:
        counts[check] = counts.get(check, 0) + 1
        if counts[check] <= MAX_MESSAGES_PER_CHECK:     # past the cap: counted, not stored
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
    # Single-valued groups, in one walk over the edges: the groups are disjoint, so each
    # edge counts towards at most one (group, from-node) pair. O(E log E) whatever the
    # number of groups (a walk per group would be O(groups x E)). Reported by group,
    # then node id.
    count: dict[tuple[int, str], int] = {}
    for e in g.edges:
        i = schema.group_of.get(e.rel)
        if i is not None:
            count[(i, e.src)] = count.get((i, e.src), 0) + 1
    for (i, nid), c in sorted(count.items()):
        if c > 1:
            fail("V5", f"node {nid}: {c} edges from single-valued group {i} ({min(schema.functional[i])}, ...)")

    # V4: the Contains tree. Who may contain whom (PG-1.1 added the Section level):
    #
    #     parent     may contain
    #     ---------  -----------------------------------------------------------
    #     Document   Section, Sentence, Entity, Discarded
    #     Section    Sentence
    #     Sentence   Fact, Quantity, TimeRef, Entity, Uncertainty, Discarded
    #
    # and every child's spans lie inside its parent's (the Document is all of D).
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
        if ck not in CONTAINS.get(pk, ()):
            fail("V4", f"edge {e.id}: a {pk} cannot contain a {ck}")
    # Sections throughout or not at all: once a graph has a Section, a Sentence hanging
    # straight off the Document is an error, so every mention of a sectioned graph sits in
    # some Section. (A document-level Entity or Discarded node may not, and nothing here
    # checks that a Section's type names the field its bytes really are: PG-1.2 adds that
    # layout check before any rule may read Section membership.)
    sectioned = any(n.kind == "Section" for n in g.nodes)
    reach: dict[str, bool] = {}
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
        if not reaches_document(n.id, parent, nodes, reach):
            fail("V4", f"node {n.id}: its Contains chain does not reach the Document")
        p = nodes[parent[n.id]]
        if not n.spans and p.kind != "Document":
            fail("V4", f"node {n.id}: a span-less node must hang directly off the Document")
        if sectioned and n.kind == "Sentence" and p.kind == "Document":
            fail("V4", f"node {n.id}: a Sentence outside every Section, in a document that has Sections")
        if p.kind != "Document":
            for s in n.spans:
                if not _inside(s, p.spans):
                    fail("V4", f"node {n.id}: span {list(s)} is not inside its parent {p.id}")
    for i, j, s, e in overlapping_sections(g.nodes):
        fail("V4", f"node {g.nodes[j].id}: its span [{s}, {e}) overlaps Section {g.nodes[i].id}")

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
            elif n.spans[0][1] - n.spans[0][0] > MAX_VALUE_SPAN:
                fail("V7", f"node {n.id}: a value span is longer than {MAX_VALUE_SPAN} bytes")
            elif _span_ok(doc, *n.spans[0]):
                s, e = n.spans[0]
                if read_value(n.kind, doc[s:e]) != n.value:
                    fail("V7", f"node {n.id}: re-reading its span does not give its value")
        elif n.value is not None:
            fail("V7", f"node {n.id}: only Quantity and TimeRef nodes carry values")

    # V9: bytes no mention accounts for (a measure, not a gate).
    spans = [sp for n in g.nodes if n.kind in P.MENTION_KINDS for sp in n.spans if 0 <= sp[0] < sp[1] <= len(doc)]
    for check in sorted(counts, key=lambda c: int(c[1:])):
        if counts[check] > MAX_MESSAGES_PER_CHECK:
            f.append(Failure(check, f"... and {counts[check] - MAX_MESSAGES_PER_CHECK} more {check} failures "
                                    f"({MAX_MESSAGES_PER_CHECK} messages are kept per check)"))
    return f, len(doc) - covered_bytes(spans)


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
    except Exception as e:                   # defence in depth: never crash a batch run
        return Report(False, (Failure("V8", f"unreadable graph ({type(e).__name__})"),), None)
    try:
        failures, unaccounted = check_graph(g, doc, schema, read_value)
    except Exception as e:                   # a check that cannot finish is a failure, not a pass
        return Report(False, (Failure("V8", f"a check could not finish ({type(e).__name__})"),), None)
    try:
        canonical = P.dumps(g)
    except (TypeError, ValueError):          # cannot happen after loads; fail closed anyway
        canonical = b""
    if canonical != bytes(raw):
        failures.append(Failure("V10", "the input is not the canonical serialization of its graph"))
    if failures:
        return Report(False, tuple(failures), None, unaccounted)
    return Report(True, (), Verified(g, P.digest(canonical), unaccounted, schema.name), unaccounted)
