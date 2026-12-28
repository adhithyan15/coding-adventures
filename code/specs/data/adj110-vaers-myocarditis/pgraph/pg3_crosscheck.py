"""pg3_crosscheck.py -- PG-3: the Rust and Python implementations agree (spec 10.1).

    python3 -I pgraph/pg3_crosscheck.py --build --out results/pg3_crosscheck.json

PG-3 makes the Rust crate ``adj-provenance-graph`` (its ``pgraph`` executable) the
primary implementation of the provenance-graph stack. This Python reference stays as an
independent second implementation, and this script is the proof that the two agree:

    seeded generator ──▶ synthetic documents + graphs ──┬─▶ Python: verify, dumps, lower, compare
      (half valid, half one mutation each)              └─▶ Rust:   pgraph batch
                                                              │
                         every field compared, per graph ◀────┘

For every graph both must give exactly:

* the set of failure codes (V0 to V10; messages may differ);
* the V9 measure (bytes covered by no mention), whenever the graph parsed;
* the canonical writer's bytes for the parsed graph (``dumps(loads(raw))``), valid or not;
* for a valid graph: the canonical bytes, the digest, the lowered ``node/value/edge``
  facts and the ``cmp`` facts;
* whether the document atom is accepted.

The corpus
----------
Documents are synthetic: filler words, a few invented mention words, numbers with lab
units, dates and durations, and some non-ASCII words so that UTF-8 boundaries are
exercised. **No VAERS text is used or read.** Each document gets a valid graph under one
of the two task schemas (ADJ109's and ADJ110's, read from ``schemas/*.json``, the same
files the Rust executable reads). Under ADJ110's schema half the documents are
*sectioned* (PG-1.1): four fields under the header lines of ADJ110 5.3, each non-empty
field a ``Section`` node holding its Sentences, so the corpus has flat and sectioned
graphs side by side, and the Section mutation classes (a Section outside its
Document, a Sentence across two Sections, sectioned and unsectioned Sentences mixed,
overlapping Sections, a Section type outside the schema, a Section in a Section) have
graphs to break. Half the corpus is those valid graphs; the other half
is valid graphs with one mutation each, aimed at one check. Every check V0 to V10 has
several mutation classes (V9 is a measure, so its mutations keep the graph valid and
move the measure). The label is only for the report: the expected answer is whatever
the Python reference says, and Rust must say the same. The report also counts, per check,
how often Python did report the aimed-at check (``aimed_check_fired``), so the labels are
measured rather than assumed. ADJ109's schema has no value or ``Discarded`` types, so the
V7 classes and a few others apply to ADJ110 graphs only; a class that does not apply to a
graph is skipped and another is drawn.

The negative control
--------------------
A second Rust build with the test-only feature ``control-skip-v5`` skips check V5. Run
on the same corpus, it must disagree with Python (on the V5 mutations at least). A
cross-check that cannot tell a broken verifier from a correct one proves nothing.

Output: ``results/pg3_crosscheck.json`` holds counts only. Timings (graphs per second
for each implementation, on one core) are printed, not written, so the results file is
byte-identical across reruns. Host services (files, the ``pgraph`` processes, cargo)
are bound in ``main`` and ``run_batch``; the generator and the comparison are pure.
"""

from __future__ import annotations

import argparse
import copy
import hashlib
import json
import os
import random
import stat
import subprocess
import sys
import tempfile
import time
from collections import Counter
from dataclasses import dataclass
from dataclasses import field as dc_field

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(HERE, "..", "rulebook"))

import compare as C  # noqa: E402  (rulebook/compare.py)

import lower as L  # noqa: E402
import pg as P  # noqa: E402
import values as VAL  # noqa: E402
import verify as V  # noqa: E402

CRATE = os.path.normpath(os.path.join(HERE, "..", "..", "..", "..", "packages", "rust", "adj-provenance-graph"))
CHECKS = tuple(f"V{i}" for i in range(11))
SCHEMA_NAMES = ("adj109", "adj110")
LIMITS = P.Limits()


def load_schema(name: str) -> P.Schema:
    with open(os.path.join(HERE, "schemas", f"{name}.json"), encoding="utf-8") as fh:
        return P.Schema.from_json(fh.read())


# ---------------------------------------------------------------------------------------
# Synthetic documents
# ---------------------------------------------------------------------------------------

FILLER = ("the", "was", "on", "and", "after", "with", "ref", "noted", "seen", "then", "of", "at", "by", "for")
#: Multi-byte UTF-8 words (2, 3 and 4 bytes per character) for the V1 boundary checks.
NON_ASCII = ("café", "naïve", "über", "señal", "—", "→", "日本", "𝛼β")
MENTION_WORDS = ("alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel", "india", "kilo", "lima")
MAGNITUDES = ("0", "0.04", "0.040", "0.0401", "0.03", "12", "5.0", "123.5", "7", "999999999999.999999999999")
UNIT_SURFACES = ("ng/mL", "ng/ml", "NG/ML", "ng/L", "pg/mL", "ug/L", "mg/dL", "mg/L", "U/L", "IU/L", "%", "ms",
                 "bpm", "mmHg")
DATES = ("2021-05-03", "2020-02-29", "1999-12-31", "5/3/2021", "12/31/2020", "2/29/2020", "1/1/2000")
DURATIONS = ("2 days", "1 day", "3hrs", "10 Hours", "1 week", "0 days", "9999 hours", "2 Weeks")
SCORES = ("0", "1", "0.5", "0.91", "0.12345", "0.000001")


@dataclass
class Token:
    kind: str           # word, mention, quantity, date, duration, foreign
    start: int
    end: int


@dataclass
class Doc:
    data: bytes
    sentences: list[tuple[int, int, list[Token]]]   # (start, end, tokens)
    boilerplate: tuple[int, int] | None
    #: (type, start, end, indices into ``sentences``) for each non-empty field of a
    #: sectioned document (PG-1.1); empty for a flat one.
    sections: list[tuple[str, int, int, list[int]]] = dc_field(default_factory=list)


#: The ADJ110 5.3 layout: each field under an ASCII header line, in this order, an empty
#: field kept as its header. The second item is the field's Section type, which must be
#: in the schema's Section vocabulary (``can_section``).
SECTION_FIELDS = (("SYMPTOM_TEXT", "symptom_text"), ("LAB_DATA", "lab_data"), ("HISTORY", "history"),
                  ("CUR_ILL", "cur_ill"))


def can_section(schema: P.Schema) -> bool:
    """Sectioned documents are drawn only for a schema whose Section vocabulary holds the
    four field types (ADJ110's; ADJ109's has no Sections)."""
    return {t for _, t in SECTION_FIELDS} <= schema.types.get("Section", frozenset())


def _sentence(rng: random.Random, out: bytearray) -> tuple[int, int, list[Token]]:
    """One synthetic sentence appended to ``out``, with its token offsets."""
    s_start = len(out)
    tokens = []
    for ti in range(rng.randint(2, 10)):
        if ti:
            out += b" "
        r = rng.random()
        if r < 0.35:
            kind, text = "word", rng.choice(FILLER)
        elif r < 0.62:
            kind, text = "mention", " ".join(rng.choice(MENTION_WORDS) for _ in range(rng.randint(1, 2)))
        elif r < 0.74:
            kind = "quantity"
            text = rng.choice(MAGNITUDES) + rng.choice(("", " ")) + rng.choice(UNIT_SURFACES)
        elif r < 0.82:
            kind, text = "date", rng.choice(DATES)
        elif r < 0.90:
            kind, text = "duration", rng.choice(DURATIONS)
        else:
            kind, text = "foreign", rng.choice(NON_ASCII)
        b = text.encode("utf-8")
        tokens.append(Token(kind, len(out), len(out) + len(b)))
        out += b
    if rng.random() < 0.25:                      # a lab pair: a result and its limit, one unit
        unit = rng.choice(UNIT_SURFACES)
        for ti, kind in enumerate(("lab_result", "lab_limit")):
            out += b" "
            if ti:                                # the cue word "ref" between them
                tokens.append(Token("word", len(out), len(out) + 3))
                out += b"ref "
            text = (rng.choice(MAGNITUDES) + rng.choice(("", " ")) + unit).encode("utf-8")
            tokens.append(Token(kind, len(out), len(out) + len(text)))
            out += text
    out += b"."
    return (s_start, len(out), tokens)


def make_document(rng: random.Random, sectioned: bool = False) -> Doc:
    """A few sentences of synthetic tokens, with byte offsets recorded as they are written.

    A flat document is one to four sentences, then maybe a boilerplate line. A sectioned
    document (PG-1.1) has the ADJ110 5.3 layout, each field holding zero to three
    sentences and maybe the boilerplate line::

        SYMPTOM_TEXT:\n<sentences>\n\nLAB_DATA:\n<sentences>\n\nHISTORY:\n\n\nCUR_ILL:\n<sentences>\n
                                                          (an empty field: its header only)
    """
    if sectioned:
        return _sectioned_document(rng)
    out = bytearray()
    sentences = []
    for si in range(rng.randint(1, 4)):
        if si:
            out += b" "
        sentences.append(_sentence(rng, out))
    boilerplate = None
    if rng.random() < 0.3:
        out += b" "
        start = len(out)
        out += b"Sent by fax."
        boilerplate = (start, len(out))
    return Doc(bytes(out), sentences, boilerplate)


def _sectioned_document(rng: random.Random) -> Doc:
    out = bytearray()
    sentences: list[tuple[int, int, list[Token]]] = []
    sections: list[tuple[str, int, int, list[int]]] = []
    boilerplate = None
    for fi, (header, type_) in enumerate(SECTION_FIELDS):
        out += (b"\n" if fi else b"") + header.encode("ascii") + b":\n"
        start = len(out)
        idx = []
        for si in range(rng.randint(0, 3)):
            if si:
                out += b" "
            idx.append(len(sentences))
            sentences.append(_sentence(rng, out))
        if idx and boilerplate is None and rng.random() < 0.2:   # inside the field, off the Document
            out += b" "
            b_start = len(out)
            out += b"Sent by fax."
            boilerplate = (b_start, len(out))
        if len(out) > start:
            sections.append((type_, start, len(out), idx))
        out += b"\n"
    return Doc(bytes(out), sentences, boilerplate, sections)


# ---------------------------------------------------------------------------------------
# Valid graphs
# ---------------------------------------------------------------------------------------

class IdPool:
    """Distinct, shuffled id numbers, so the canonical order is never the build order
    (and ``n10`` must sort after ``n9``)."""

    def __init__(self, rng: random.Random, prefix: str, count: int):
        top = max(4 * count, 40)
        numbers = rng.sample(range(top), count) if rng.random() < 0.8 else \
            rng.sample(range(1_000_000, 9_999_999), count)
        self.ids = [f"{prefix}{k}" for k in numbers]

    def take(self) -> str:
        return self.ids.pop()


def make_graph(rng: random.Random, doc: Doc, schema: P.Schema) -> P.Graph:
    """A graph that passes V0-V10 under ``schema``. Types are drawn from the schema at
    random (the verifier checks structure, not meaning), values are read from the bytes
    by the reference reader, and edges are drawn from the schema's allowed pairs."""
    types = {k: sorted(v) for k, v in schema.types.items()}
    word_spans = [(t.start, t.end) for _, _, toks in doc.sentences for t in toks if t.kind in ("word", "foreign")]
    budget = 6 + sum(len(toks) for _, _, toks in doc.sentences) * 2
    nids, eids = IdPool(rng, "n", budget), IdPool(rng, "e", budget * 3 + 20)
    enum = (lambda: rng.choice(P.POLARITIES), lambda: rng.choice(P.MODALITIES), lambda: rng.choice(P.ORIGINS))
    nodes: list[P.Node] = []
    edges: list[P.Edge] = []

    def node(kind, type_, spans, value=None):
        n = P.Node(nids.take(), kind, type_, tuple(spans), enum[0](), enum[1](), enum[2](), value,
                   rng.choice(SCORES) if rng.random() < 0.3 else None)
        nodes.append(n)
        return n

    def cues(k):
        return tuple(rng.sample(word_spans, min(k, len(word_spans))))

    def edge(rel, src, dst, origin, cue=()):
        edges.append(P.Edge(eids.take(), rel, src.id, dst.id, tuple(cue), enum[0](), enum[1](), origin))

    def contains(parent, child):
        edge("Contains", parent, child, "structural", cues(rng.randint(0, 1)))

    limit_of: list[tuple[P.Node, P.Node]] = []        # (reference_limit, result_value) pairs to link
    root = node("Document", "document", ())
    home: dict[int, P.Node] = {}                       # sentence index -> its Section (PG-1.1)
    for type_, start, end, idx in doc.sections:
        sec = node("Section", type_, [(start, end)])
        contains(root, sec)
        home.update((i, sec) for i in idx)
    for si, (s_start, s_end, toks) in enumerate(doc.sentences):
        sent = node("Sentence", "sentence", [(s_start, s_end)])
        contains(home.get(si, root), sent)
        mention_spans = [(t.start, t.end) for t in toks if t.kind == "mention"]
        result = None
        for t in toks:
            if rng.random() < 0.15:
                continue
            span = (t.start, t.end)
            value = None
            if t.kind in ("lab_result", "lab_limit") and "Quantity" in types:
                value = VAL.read_value("Quantity", doc.data[t.start:t.end])
                n = node("Quantity", "result_value" if t.kind == "lab_result" else "reference_limit", [span], value)
                if t.kind == "lab_result":
                    result = n
                elif result is not None and rng.random() < 0.9:
                    limit_of.append((n, result))
            elif t.kind in ("quantity", "date", "duration") and "Quantity" in types:
                kind = "Quantity" if t.kind == "quantity" else "TimeRef"
                value = VAL.read_value(kind, doc.data[t.start:t.end])
                n = node(kind, rng.choice(types[kind]), [span], value)
            elif t.kind == "word":
                if rng.random() < 0.5 and "Uncertainty" in types:
                    n = node("Uncertainty", rng.choice(types["Uncertainty"]), [span])
                elif "Discarded" in types:
                    n = node("Discarded", rng.choice(types["Discarded"]), [span])
                else:
                    continue
            else:                                    # mention, foreign, or a value under adj109
                r = rng.random()
                if r < 0.15 and "Entity" in types:
                    n = node("Entity", rng.choice(types["Entity"]), [span])
                else:
                    spans = [span]
                    if r > 0.9 and len(mention_spans) > 1:
                        spans.append(rng.choice([m for m in mention_spans if m != span] or [span]))
                    n = node("Fact", rng.choice(types["Fact"]), spans)
            contains(sent, n)
    if doc.boilerplate and "Discarded" in types:
        contains(root, node("Discarded", "boilerplate", [doc.boilerplate]))
    for _ in range(rng.randint(0, 3)):
        contains(root, node("Entity", rng.choice(types["Entity"]), ()))

    # Semantic edges: draw from the schema's allowed pairs, one per functional group per node.
    by_type: dict[str, list[P.Node]] = {}
    for n in nodes:
        by_type.setdefault(n.type, []).append(n)
    candidates = [(rel, a, b) for rel in sorted(schema.rels) for (ta, tb) in sorted(schema.rels[rel])
                  for a in by_type.get(ta, ()) for b in by_type.get(tb, ())]
    rng.shuffle(candidates)
    used: set[tuple[int, str]] = set()
    for lim, res in limit_of:
        if "limit_of" in schema.rels:
            used.update((i, lim.id) for i, g in enumerate(schema.functional) if "limit_of" in g)
            cue = cues(1)
            edge("limit_of", lim, res, "extracted" if cue else "inferred", cue)
    for rel, a, b in candidates[: rng.randint(0, 10)]:
        groups = [i for i, g in enumerate(schema.functional) if rel in g]
        if any((i, a.id) in used for i in groups):
            continue
        used.update((i, a.id) for i in groups)
        origin = rng.choice(P.ORIGINS)
        cue = cues(rng.randint(1, 2)) if origin == "extracted" else cues(rng.randint(0, 1)) if origin == "structural" else ()
        if origin == "extracted" and not cue:
            origin, cue = "inferred", ()
        edge(rel, a, b, origin, cue)
    return P.Graph.for_document(doc.data, nodes, edges)


# ---------------------------------------------------------------------------------------
# Mutations: one each, aimed at one check
# ---------------------------------------------------------------------------------------
#
# A mutation takes (rng, case) and returns (doc, raw), or None when it does not apply to
# this graph (no value node, one sentence only, ...); another class is then drawn. Most
# work on the parsed JSON object and re-serialize canonically (so that only the aimed-at
# property is wrong); the V8 and V10 classes edit the bytes.

@dataclass
class Case:
    doc: bytes
    graph: P.Graph
    raw: bytes
    schema: P.Schema
    sentence_ids: list[str]
    word_spans: list[tuple[int, int]]

    def obj(self) -> dict:
        return json.loads(self.raw)


def make_case(rng: random.Random, schema: P.Schema) -> Case:
    """A synthetic document and its valid graph. Under a schema with the four Section
    types (ADJ110's), half the documents are sectioned (PG-1.1); the draw is made only
    for such a schema, so ADJ109 documents come from the same stream as before."""
    sectioned = can_section(schema) and rng.random() < 0.5
    doc = make_document(rng, sectioned)
    g = make_graph(rng, doc, schema)
    return Case(doc.data, g, P.dumps(g), schema, [n.id for n in g.nodes if n.kind == "Sentence"],
                [(t.start, t.end) for _, _, ts in doc.sentences for t in ts if t.kind in ("word", "foreign")])


def node_key(o: dict):
    try:
        first = o["spans"][0] if o["spans"] else [-1, -1]
        return (int(first[0]), int(first[1]), P.id_number(o["id"]))
    except (KeyError, IndexError, TypeError, ValueError):
        return None


def canon(obj: dict) -> bytes:
    """Serialize as ``dumps`` would: re-sort nodes and edges when their keys allow."""
    o = copy.deepcopy(obj)
    if isinstance(o.get("nodes"), list) and all(isinstance(n, dict) for n in o["nodes"]):
        keys = [node_key(n) for n in o["nodes"]]
        if None not in keys:
            o["nodes"] = [n for _, n in sorted(zip(keys, o["nodes"], strict=True), key=lambda kn: kn[0])]
    if isinstance(o.get("edges"), list):
        try:
            o["edges"] = sorted(o["edges"], key=lambda e: P.id_number(e["id"]))
        except (KeyError, TypeError, ValueError):
            pass
    return json.dumps(o, sort_keys=True, separators=(",", ":"), ensure_ascii=True).encode("utf-8")


def pick(rng, items):
    items = list(items)
    return rng.choice(items) if items else None


def nodes_where(o, pred):
    return [n for n in o["nodes"] if pred(n)]


def mentions(o, kinds=("Fact", "Quantity", "TimeRef", "Uncertainty", "Discarded", "Entity")):
    return nodes_where(o, lambda n: n["kind"] in kinds and n["spans"])


def semantic_edges(o):
    return [e for e in o["edges"] if e["rel"] != "Contains"]


def with_obj(case, fn, rng):
    o = case.obj()
    if fn(o, rng) is False:
        return None
    return case.doc, canon(o)


def edit(fn):
    """Lift ``fn(obj, rng) -> False | None`` into a mutation."""
    return lambda rng, case: with_obj(case, fn, rng)


def set_span(kinds, make):
    def f(o, rng):
        n = pick(rng, mentions(o, kinds))
        if n is None:
            return False
        s, e = n["spans"][0]
        n["spans"][0] = make(s, e, rng)
    return f


def m_v0_other_doc(rng, case):
    return case.doc + rng.choice((b" ", b"x", b"\xff")), case.raw


def m_v1_split_char(rng, case):
    doc = case.doc
    conts = [i for i in range(1, len(doc)) if 0x80 <= doc[i] <= 0xBF]
    if not conts:
        return None
    i = rng.choice(conts)
    o = case.obj()
    e = pick(rng, semantic_edges(o) + o["edges"])
    if e is None:
        return None
    e["cue_spans"] = [[i - 1, i]] if rng.random() < 0.5 else [[i, min(i + 3, len(doc))]]
    if e["origin"] == "inferred":
        e["origin"] = "structural"
    return doc, canon(o)


def m_v1_cue(where):
    def f(rng, case):
        o = case.obj()
        e = pick(rng, o["edges"])
        if e is None:
            return None
        n = len(case.doc)
        e["cue_spans"] = [where(n)]
        if e["origin"] == "inferred":
            e["origin"] = "structural"
        return case.doc, canon(o)
    return f


def m_v2(side):
    def f(rng, case):
        o = case.obj()
        doc = case.doc
        cands = []
        for n in mentions(o, ("Fact", "Quantity", "TimeRef")):
            s, e = n["spans"][0]
            # The new boundary must fall between two word bytes (so a word is cut) and on a
            # character boundary (a UTF-8 continuation byte 10xxxxxx there would be V1).
            if e - s >= 2 and V.is_word_byte(doc[s]) and V.is_word_byte(doc[s + 1]) and side == "start" \
                    and doc[s + 1] & 0xC0 != 0x80:
                cands.append((n, [s + 1, e]))
            if e - s >= 2 and V.is_word_byte(doc[e - 1]) and V.is_word_byte(doc[e - 2]) and side == "end" \
                    and doc[e - 1] & 0xC0 != 0x80:
                cands.append((n, [s, e - 1]))
        if not cands:
            return None
        n, span = rng.choice(cands)
        n["spans"][0] = span
        return doc, canon(o)
    return f


def m_v3_dup_node(o, rng):
    if len(o["nodes"]) < 2:
        return False
    a, b = rng.sample(o["nodes"], 2)
    b["id"] = a["id"]


def m_v3_bad_node(o, rng):
    n = rng.choice(o["nodes"])
    old = n["id"]
    new = rng.choice(("n0" + old[1:], "x" + old[1:], "n12345678", "N" + old[1:], "n", "n-" + old[1:]))
    n["id"] = new
    for e in o["edges"]:
        e["from"] = new if e["from"] == old else e["from"]
        e["to"] = new if e["to"] == old else e["to"]


def m_v3_dup_edge(o, rng):
    if len(o["edges"]) < 2:
        return False
    a, b = rng.sample(o["edges"], 2)
    b["id"] = a["id"]


def m_v3_bad_edge(o, rng):
    if not o["edges"]:
        return False
    e = rng.choice(o["edges"])
    e["id"] = rng.choice(("e0" + e["id"][1:], "E" + e["id"][1:], "e", "e12345678", "n" + e["id"][1:]))


def m_v3_dangling(o, rng):
    if not o["edges"]:
        return False
    rng.choice(o["edges"])[rng.choice(("from", "to"))] = "n9999999"


def doc_id(o):
    return next(n["id"] for n in o["nodes"] if n["kind"] == "Document")


def m_v4_two_documents(o, rng):
    o["nodes"].append({"id": "n9999998", "kind": "Document", "type": "document", "spans": [], "polarity": "Affirmed",
                       "modality": "Present", "origin": "structural"})


def m_v4_contains_origin(o, rng):
    e = pick(rng, [e for e in o["edges"] if e["rel"] == "Contains"])
    if e is None:
        return False
    e["origin"] = rng.choice(("extracted", "inferred"))
    e["cue_spans"] = [] if e["origin"] == "inferred" else (e["cue_spans"] or [[0, 1]])


def m_v4_two_parents(o, rng):
    sents = nodes_where(o, lambda n: n["kind"] == "Sentence")
    child = pick(rng, [e["to"] for e in o["edges"] if e["rel"] == "Contains"])
    if not sents or child is None:
        return False
    o["edges"].append({"id": "e9999997", "rel": "Contains", "from": rng.choice(sents)["id"], "to": child,
                       "cue_spans": [], "polarity": "Affirmed", "modality": "Present", "origin": "structural"})


def m_v4_reparent(o, rng):
    """Document contains a Fact, Quantity, TimeRef or Uncertainty directly, or a mention
    contains a mention. (An Entity or Discarded node may hang off the Document.)"""
    kind = {n["id"]: n["kind"] for n in o["nodes"]}
    e = pick(rng, [e for e in o["edges"] if e["rel"] == "Contains" and e["from"] != doc_id(o)
                   and kind.get(e["to"]) in ("Fact", "Quantity", "TimeRef", "Uncertainty")])
    if e is None:
        return False
    other = pick(rng, [n["id"] for n in mentions(o) if n["id"] != e["to"]])
    e["from"] = doc_id(o) if rng.random() < 0.5 or other is None else other


def m_v4_orphan(o, rng):
    e = pick(rng, [e for e in o["edges"] if e["rel"] == "Contains"])
    if e is None:
        return False
    o["edges"].remove(e)


def m_v4_cycle(o, rng):
    sents = [e for e in o["edges"] if e["rel"] == "Contains" and e["from"] == doc_id(o)
             and any(n["id"] == e["to"] and n["kind"] == "Sentence" for n in o["nodes"])]
    if len(sents) < 2:
        return False
    a, b = rng.sample(sents, 2)
    a["from"], b["from"] = b["to"], a["to"]


def m_v4_document_spans(o, rng):
    next(n for n in o["nodes"] if n["kind"] == "Document")["spans"] = [[0, 1]]


def m_v4_spanless(o, rng):
    n = pick(rng, mentions(o, ("Fact", "Uncertainty", "Discarded")))
    if n is None:
        return False
    n["spans"] = []


def m_v4_outside_parent(rng, case):
    o = case.obj()
    if len(case.sentence_ids) < 2:
        return None
    n = pick(rng, mentions(o, ("Fact", "Uncertainty", "Entity")))
    if n is None:
        return None
    parent = next((e["from"] for e in o["edges"] if e["rel"] == "Contains" and e["to"] == n["id"]), None)
    sents = {s["id"]: s["spans"][0] for s in o["nodes"] if s["kind"] == "Sentence"}
    elsewhere = [w for w in case.word_spans if parent in sents and not (sents[parent][0] <= w[0] < sents[parent][1])]
    if not elsewhere:
        return None
    n["spans"][-1] = list(rng.choice(elsewhere))
    return case.doc, canon(o)


def m_v4_entity_under_sentence(o, rng):
    s = pick(rng, nodes_where(o, lambda n: n["kind"] == "Sentence"))
    if s is None:
        return False
    o["nodes"].append({"id": "n9999996", "kind": "Entity", "type": "patient" if "patient" in json.dumps(o) else
                       "vaccination", "spans": [], "polarity": "Affirmed", "modality": "Present", "origin": "inferred"})
    o["edges"].append({"id": "e9999996", "rel": "Contains", "from": s["id"], "to": "n9999996", "cue_spans": [],
                       "polarity": "Affirmed", "modality": "Present", "origin": "structural"})


def m_v4_self_loop(o, rng):
    e = pick(rng, [e for e in o["edges"] if e["rel"] == "Contains"])
    if e is None:
        return False
    e["from"] = e["to"]


# Sections (PG-1.1). These apply to sectioned graphs (ADJ110 only), except that
# ``mixed_sections`` can also put one Section into a flat ADJ110 graph.

def sections_of(o) -> list[dict]:
    """The Section nodes, in document order."""
    return sorted(nodes_where(o, lambda n: n["kind"] == "Section" and n["spans"]), key=lambda n: n["spans"][0])


def contains_edge_to(o, nid: str) -> dict | None:
    return next((e for e in o["edges"] if e["rel"] == "Contains" and e["to"] == nid), None)


def sentences_in(o, sec: dict) -> list[dict]:
    ids = {e["to"] for e in o["edges"] if e["rel"] == "Contains" and e["from"] == sec["id"]}
    return [n for n in o["nodes"] if n["id"] in ids and n["kind"] == "Sentence"]


def section_node(nid: str, type_: str, span) -> dict:
    return {"id": nid, "kind": "Section", "type": type_, "spans": [list(span)], "polarity": "Affirmed",
            "modality": "Present", "origin": "structural"}


def contains_obj(eid: str, src: str, dst: str) -> dict:
    return {"id": eid, "rel": "Contains", "from": src, "to": dst, "cue_spans": [], "polarity": "Affirmed",
            "modality": "Present", "origin": "structural"}


def m_v4_section_outside_document(o, rng):
    """A Section outside its Document's tree: its Contains edge dropped, or moved to come
    from a Sentence or a mention."""
    sec = pick(rng, sections_of(o))
    if sec is None:
        return False
    e = contains_edge_to(o, sec["id"])
    hosts = [n["id"] for n in o["nodes"] if n["kind"] not in ("Document", "Section")]
    if rng.random() < 0.4 or not hosts:
        o["edges"].remove(e)
    else:
        e["from"] = rng.choice(hosts)


def m_v1_section_past_end(rng, case):
    """A Section whose span runs past the end of D (V1; its Sentences stay inside it)."""
    o = case.obj()
    sec = pick(rng, sections_of(o))
    if sec is None:
        return None
    sec["spans"][0] = [sec["spans"][0][0], len(case.doc) + rng.randint(1, 9)]
    return case.doc, canon(o)


def m_v4_sentence_across_sections(o, rng):
    """A Sentence that runs on into the next Section, or back into the previous one."""
    secs = sections_of(o)
    moves = [(sent, "end", b["spans"][0][1]) for a, b in zip(secs, secs[1:], strict=False) for sent in sentences_in(o, a)]
    moves += [(sent, "start", a["spans"][0][0]) for a, b in zip(secs, secs[1:], strict=False)
              for sent in sentences_in(o, b)]
    if not moves:
        return False
    sent, side, at = rng.choice(moves)
    sent["spans"][0][1 if side == "end" else 0] = at


def m_v4_mixed_sections(rng, case):
    """Some Sentences in Sections and some not: a Sentence of a sectioned graph moved up to
    the Document, or a flat graph given one Section around one of its Sentences."""
    o = case.obj()
    secs = sections_of(o)
    if secs:
        sent = pick(rng, [n for sec in secs for n in sentences_in(o, sec)])
        if sent is None:
            return None
        contains_edge_to(o, sent["id"])["from"] = doc_id(o)
        return case.doc, canon(o)
    sents = nodes_where(o, lambda n: n["kind"] == "Sentence" and n["spans"])
    if not can_section(case.schema) or len(sents) < 2:
        return None
    sent = rng.choice(sents)
    o["nodes"].append(section_node("n9999994", rng.choice(sorted(case.schema.types["Section"])), sent["spans"][0]))
    o["edges"].append(contains_obj("e9999994", doc_id(o), "n9999994"))
    contains_edge_to(o, sent["id"])["from"] = "n9999994"
    return case.doc, canon(o)


def m_v4_overlapping_sections(o, rng):
    """Two Sections over some of the same bytes: one stretched over its neighbour, or a
    second Section over a field's exact bytes."""
    secs = sections_of(o)
    r = rng.random()
    if r < 0.3 and secs:
        twin = rng.choice(secs)
        types = sorted({t for _, t in SECTION_FIELDS} - {twin["type"]})
        o["nodes"].append(section_node("n9999993", rng.choice(types), twin["spans"][0]))
        o["edges"].append(contains_obj("e9999993", doc_id(o), "n9999993"))
        return None
    if len(secs) < 2:
        return False
    i = rng.randrange(len(secs) - 1)
    a, b = secs[i], secs[i + 1]
    if r < 0.65:
        a["spans"][0][1] = b["spans"][0][1]          # a swallows b
    else:
        b["spans"][0][0] = a["spans"][0][0]          # b starts where a does


def m_v5_section_type(rng, case):
    """A Section type outside the schema's Section vocabulary."""
    o = case.obj()
    sec = pick(rng, sections_of(o))
    if sec is None:
        return None
    allowed = case.schema.types.get("Section", frozenset())
    sec["type"] = rng.choice([t for t in ("labs", "symptoms", "zzz_section", "sentence", "document", "untyped",
                                          "chest_pain", "lab_data_2") if t not in allowed])
    return case.doc, canon(o)


def m_v4_section_under_section(o, rng):
    """A Section inside a Section: a neighbour moved under it, or a new Section nested over
    one of its Sentences (with that Sentence moved into it)."""
    secs = sections_of(o)
    if not secs:
        return False
    if len(secs) >= 2 and rng.random() < 0.5:
        a, b = rng.sample(secs, 2)
        contains_edge_to(o, b["id"])["from"] = a["id"]
        return None
    a = rng.choice(secs)
    sent = pick(rng, sentences_in(o, a))
    if sent is None:
        return False
    o["nodes"].append(section_node("n9999992", a["type"], sent["spans"][0]))
    o["edges"].append(contains_obj("e9999992", a["id"], "n9999992"))
    contains_edge_to(o, sent["id"])["from"] = "n9999992"


def m_v5_field(field, values, where=None):
    def f(o, rng):
        n = pick(rng, o["nodes"] if where is None else nodes_where(o, where))
        if n is None:
            return False
        n[field] = rng.choice([v for v in values if v != n[field]])   # a change, not a no-op
    return f


def m_v5_unknown_type(rng, case):
    """A type word outside the node kind's vocabulary: unknown, or another kind's."""
    o = case.obj()
    n = pick(rng, o["nodes"])
    allowed = case.schema.types.get(n["kind"], ())
    n["type"] = rng.choice([t for t in ("zzz_unknown", "sentence", "document", "untyped", "patient") if t not in allowed])
    return case.doc, canon(o)


def m_v5_edge_enum(o, rng):
    e = pick(rng, o["edges"])
    if e is None:
        return False
    field = rng.choice(("polarity", "modality", "origin"))
    e[field] = rng.choice({"polarity": ("Inherit", "affirmed"), "modality": ("Inherit", "present"),
                           "origin": ("guessed", "Extracted")}[field])


def m_v5_rel(rng, case):
    """Relabel a semantic edge with a relation the schema does not allow between its
    endpoint types (an unknown name, an IR relation outside the schema, or a schema
    relation for other types)."""
    o = case.obj()
    e = pick(rng, semantic_edges(o))
    if e is None:
        return None
    ty = {n["id"]: n["type"] for n in o["nodes"]}
    pair = (ty[e["from"]], ty[e["to"]])
    options = [r for r in ("causes", "During", "SameAs", "Refers", "result_of", "in_setting", "Before", "After")
               if pair not in case.schema.rels.get(r, ())]
    e["rel"] = rng.choice(options)
    return case.doc, canon(o)


def m_v5_swap(o, rng):
    e = pick(rng, semantic_edges(o))
    if e is None:
        return False
    e["from"], e["to"] = e["to"], e["from"]


def m_v5_functional(rng, case):
    o = case.obj()
    groups = case.schema.functional
    e = pick(rng, [e for e in semantic_edges(o) if any(e["rel"] in g for g in groups)])
    if e is None:
        return None
    twin = dict(e, id="e9999995", cue_spans=list(e["cue_spans"]))
    o["edges"].append(twin)
    return case.doc, canon(o)


def m_v6(origin):
    def f(o, rng):
        e = pick(rng, semantic_edges(o) or o["edges"])
        if e is None:
            return False
        e["origin"] = origin
        e["cue_spans"] = [] if origin == "extracted" else [[0, 1]]
    return f


def values_of(o, t=None):
    return [n for n in o["nodes"] if "value" in n and (t is None or n["value"]["t"] == t)]


def m_v7_value(t, change):
    def f(o, rng):
        n = pick(rng, values_of(o, t))
        if n is None:
            return False
        change(n["value"], rng)
    return f


def _bump_mag(v, rng):
    mag = v["mag"]
    v["mag"] = rng.choice(("7", "1.5")) if mag not in ("7", "1.5") else "0.04"


def _bump_date(v, rng):
    v["d"] = v["d"] % 28 + 1 if rng.random() < 0.7 else 1 << 40


def m_v7_value_on_fact(o, rng):
    n = pick(rng, nodes_where(o, lambda n: n["kind"] in ("Fact", "Sentence", "Entity")))
    if n is None:
        return False
    n["value"] = {"t": "date", "y": 2021, "m": 5, "d": 3}


def m_v7_missing(o, rng):
    n = pick(rng, values_of(o))
    if n is None:
        return False
    del n["value"]


def m_v7_two_spans(o, rng):
    n = pick(rng, values_of(o))
    if n is None:
        return False
    n["spans"].append(list(n["spans"][0]))


def m_v7_reread(rng, case):
    """Point a value node at other bytes: a filler word (unreadable) or a long span."""
    o = case.obj()
    n = pick(rng, values_of(o))
    if n is None or not case.word_spans:
        return None
    n["spans"][0] = list(rng.choice(case.word_spans)) if rng.random() < 0.6 or len(case.doc) <= 70 \
        else [0, len(case.doc)]
    return case.doc, canon(o)


def raw_edit(fn):
    """Lift ``fn(raw, rng) -> bytes | None`` into a mutation on the bytes."""
    def f(rng, case):
        out = fn(case.raw, rng)
        return None if out is None else (case.doc, out)
    return f


def obj_dump(fn, ensure_ascii=True, sort=True):
    """Mutate the object, then write it with ``json.dumps`` (floats, NaN and all)."""
    def f(rng, case):
        o = case.obj()
        if fn(o, rng) is False:
            return None
        return case.doc, json.dumps(o, sort_keys=sort, separators=(",", ":"), ensure_ascii=ensure_ascii).encode("utf-8")
    return f


def first_node(o, rng, kinds=("Fact", "Quantity", "TimeRef", "Uncertainty", "Entity", "Discarded", "Sentence")):
    return pick(rng, nodes_where(o, lambda n: n["kind"] in kinds)) or o["nodes"][0]


def _set(path_fn):
    return obj_dump(lambda o, rng: path_fn(o, rng))


V8_SMALL = {
    "deep": raw_edit(lambda r, rng: b"[" * rng.randint(1, 6) + r + b"]" * rng.randint(1, 6)),
    "deep_valid_json": raw_edit(lambda r, rng: r.replace(b'"spans":[', b'"spans":[[[', 1).replace(b"]]", b"]]]]", 1)),
    "dup_key": raw_edit(lambda r, rng: r.replace(b'"nodes":[{', b'"nodes":[{"kind":"Fact",', 1)),
    "dup_key_nested": raw_edit(lambda r, rng: r.replace(b'"t":"', b'"t":"date","t":"', 1) if b'"t":"' in r else None),
    "float_span": _set(lambda o, rng: first_node(o, rng).update(spans=[[0.0, 1]])),
    "exponent": raw_edit(lambda r, rng: r.replace(b'"pg":1}', b'"pg":1e0}')),
    "nan": raw_edit(lambda r, rng: r.replace(b'"pg":1}', rng.choice((b'"pg":NaN}', b'"pg":Infinity}', b'"pg":-Infinity}')))),
    "unknown_field": _set(lambda o, rng: first_node(o, rng).update(colour="red")),
    "unknown_top_field": _set(lambda o, rng: o.update(extra=[])),
    "missing_field": _set(lambda o, rng: first_node(o, rng).pop(rng.choice(sorted(P.NODE_KEYS)))),
    "missing_edge_field": _set(lambda o, rng: o["edges"][0].pop(rng.choice(sorted(P.EDGE_KEYS))) if o["edges"] else False),
    "missing_top_field": _set(lambda o, rng: o.pop(rng.choice(sorted(P.TOP_KEYS)))),
    "long_string": _set(lambda o, rng: first_node(o, rng).update(type="a" * 81)),
    "long_unicode": obj_dump(lambda o, rng: first_node(o, rng).update(type="é" * 81), ensure_ascii=False),
    "too_many_spans": _set(lambda o, rng: first_node(o, rng, ("Fact", "Discarded")).update(spans=[[0, 1]] * 17)),
    "bad_score": _set(lambda o, rng: first_node(o, rng).update(score=rng.choice(("0.910", "1.0", ".5", "2", "0.1234567")))),
    "score_not_string": obj_dump(lambda o, rng: first_node(o, rng).update(score=rng.choice((0.5, 1, True, [])))),
    "bad_sha": _set(lambda o, rng: o.update(doc_sha256=rng.choice((o["doc_sha256"].upper(), o["doc_sha256"][:-1], 5)))),
    "bad_doc_len": _set(lambda o, rng: o.update(doc_len=rng.choice((-1, LIMITS.max_doc + 1, "5", None, True)))),
    "bad_pg": _set(lambda o, rng: o.update(pg=rng.choice((2, 0, True, "1", None)))),
    "truncated": raw_edit(lambda r, rng: r[: rng.randint(0, len(r) - 1)]),
    "invalid_utf8": raw_edit(lambda r, rng: r.replace(b'"type":"', b'"type":"\xff', 1)),
    "overlong_utf8": raw_edit(lambda r, rng: r.replace(b'"type":"', b'"type":"\xc0\xaf', 1)),
    "encoded_surrogate": raw_edit(lambda r, rng: r.replace(b'"type":"', b'"type":"\xed\xa0\x80', 1)),
    "lone_surrogate": raw_edit(lambda r, rng: r.replace(b'"type":"', rng.choice((b'"type":"\\ud800', b'"type":"\\udfff',
                                                                                  b'"type":"\\ud83dx')), 1)),
    "big_int": _set(lambda o, rng: first_node(o, rng).update(spans=[[0, rng.choice((1 << 63, -(1 << 63) - 1, 10 ** 30))]])),
    "bool_span": _set(lambda o, rng: first_node(o, rng).update(spans=[[True, 1]])),
    "span_shape": _set(lambda o, rng: first_node(o, rng).update(spans=rng.choice(([[0, 1, 2]], [[0]], [0, 1], "x", [["0", 1]])))),
    "value_null": _set(lambda o, rng: first_node(o, rng).update(value=None)),
    "value_shape": _set(lambda o, rng: first_node(o, rng).update(value=rng.choice((
        {"t": "ratio", "mag": "1", "unit": "x"}, {"t": "date", "y": "2021", "m": 5, "d": 3}, {"t": "date", "y": 2021, "m": 5},
        {"t": "quantity", "mag": "01", "unit": "ng_per_ml"}, {"t": "quantity", "mag": "1e5", "unit": "ng_per_ml"},
        {"t": "quantity", "mag": 1, "unit": "ng_per_ml"}, {"t": "quantity", "mag": "1", "unit": 5},
        {"t": "duration", "n": "+1", "unit": "days"}, {"t": "quantity", "mag": "1", "unit": "u" * 81},
        {"t": 5}, [], "date", {"t": "date", "y": 2021, "m": 5, "d": 3, "x": 1})))),
    "edge_type": _set(lambda o, rng: o["edges"][0].update(**{rng.choice(("from", "to", "rel", "id")): 7})
                      if o["edges"] else False),
    "cue_shape": _set(lambda o, rng: o["edges"][0].update(cue_spans=rng.choice(("x", [[1]], [[0, 1]] * 17)))
                      if o["edges"] else False),
    "shape": raw_edit(lambda r, rng: rng.choice((b"[]", b"{}", b'"pg"', b"null", b"", b" ", b"1", b"\xef\xbb\xbf" + r,
                                                   r.replace(b'"nodes":[', b'"nodes":{"x":[', 1)))),
    "lists": _set(lambda o, rng: o.update(**{rng.choice(("nodes", "edges")): rng.choice(({}, "x", None))})),
    "node_not_object": _set(lambda o, rng: o["nodes"].append(rng.choice(([], "n1", 3)))),
}


def _too_many_nodes(rng, case):
    o = case.obj()
    proto = next(n for n in o["nodes"] if n["kind"] == "Document")
    o["nodes"] += [dict(proto, id=f"n{k}") for k in range(5_000_000, 5_000_000 + LIMITS.n_max + 1 - len(o["nodes"]))]
    return case.doc, canon(o)


V8_HEAVY = {
    "oversize": raw_edit(lambda r, rng: r + b" " * (LIMITS.max_bytes + 1 - len(r))),
    "too_many_nodes": _too_many_nodes,
    "doc_too_big": lambda rng, case: (case.doc + b" " * (LIMITS.max_doc + 1 - len(case.doc)), case.raw),
}


def _escape_first_letter(r, rng):
    i = r.find(b'"kind":"') + len(b'"kind":"')
    return r[:i] + b"\\u%04x" % r[i] + r[i + 1:]


def _swap_nodes(o, rng):
    if len(o["nodes"]) < 2:
        return False
    i, j = rng.sample(range(len(o["nodes"])), 2)
    if node_key(o["nodes"][i]) == node_key(o["nodes"][j]):
        return False
    o["nodes"][i], o["nodes"][j] = o["nodes"][j], o["nodes"][i]


def _plain_dump(fn, **kw):
    """Mutate, then write in the given order (not re-sorted)."""
    def f(rng, case):
        o = case.obj()
        if fn(o, rng) is False:
            return None
        return case.doc, json.dumps(o, separators=(",", ":"), ensure_ascii=True, **kw).encode("utf-8")
    return f


V10 = {
    "whitespace": raw_edit(lambda r, rng: rng.choice((r.replace(b":", b": ", 1), r.replace(b",", b", ", 1), b" " + r,
                                                        r + b"\n", json.dumps(json.loads(r), indent=1).encode()))),
    "key_order": _plain_dump(lambda o, rng: o.update(pg=o.pop("pg")) or o.update(doc_len=o.pop("doc_len"))),
    "node_key_order": raw_edit(lambda r, rng: _move_kind_first(r)),
    "node_order": _plain_dump(lambda o, rng: _swap_nodes(o, rng), sort_keys=True),
    "edge_order": _plain_dump(lambda o, rng: o["edges"].reverse() if len(o["edges"]) > 1 else False, sort_keys=True),
    "escape": raw_edit(_escape_first_letter),
    "escaped_sha": raw_edit(lambda r, rng: _escape_sha(r)),
    "score_null": _plain_dump(lambda o, rng: first_node(o, rng).update(score=None), sort_keys=True),
    "minus_zero": raw_edit(lambda r, rng: r.replace(b"[[0,", b"[[-0,", 1) if b"[[0," in r else None),
    "raw_unicode": obj_dump(lambda o, rng: first_node(o, rng).update(type=rng.choice(("é", "日本", "a\u007fb", "𝛼"))),
                            ensure_ascii=False),
}

#: Escapes inside a type string. Decoding gives a type outside the vocabulary, so these
#: are V5 cases (plus V10 when the escape is not the writer's own spelling, as with
#: ``\u00E9`` or ``\/``). What they really test is the reader's unescaping and the
#: writer's re-escaping, which the ``rewrite`` field compares on every case.
ESCAPED_TYPES = {
    "escaped_unicode": raw_edit(lambda r, rng: r.replace(b'"type":"', rng.choice((b'"type":"\\u00E9', b'"type":"\\u00e9',
                                                                                    b'"type":"\\/', b'"type":"\\u007f')), 1)),
    "control_char": raw_edit(lambda r, rng: r.replace(b'"type":"', rng.choice((b'"type":"\\u0001', b'"type":"\\b',
                                                                                 b'"type":"\\t', b'"type":"\\u000a')), 1)),
}


def _move_kind_first(r: bytes) -> bytes:
    o = json.loads(r)
    n = o["nodes"][0]
    o["nodes"][0] = {"kind": n["kind"], **{k: v for k, v in n.items() if k != "kind"}}
    return json.dumps(o, separators=(",", ":")).encode()


def _escape_sha(r: bytes) -> bytes:
    i = r.find(b'"doc_sha256":"') + len(b'"doc_sha256":"')
    return r[:i] + b"\\u%04x" % r[i] + r[i + 1:]


def m_v9_drop_leaf(rng, case):
    """Drop one mention (and every edge touching it): still valid, but the V9 measure moves."""
    g = case.graph
    spans = [s for n in g.nodes if n.kind in P.MENTION_KINDS for s in n.spans]
    # Only a leaf whose bytes no other mention also covers moves the measure.
    leaves = [n for n in g.nodes if n.kind in P.MENTION_KINDS and n.spans
              and V.covered_bytes([s for m in g.nodes if m.kind in P.MENTION_KINDS and m.id != n.id for s in m.spans])
              != V.covered_bytes(spans)]
    if not leaves:
        return None
    gone = rng.choice(leaves).id
    return case.doc, P.dumps(P.Graph(g.doc_sha256, g.doc_len, tuple(n for n in g.nodes if n.id != gone),
                                     tuple(e for e in g.edges if gone not in (e.src, e.dst))))


def m_v9_add_discarded(rng, case):
    g = case.graph
    covered = {i for m in g.nodes if m.kind in P.MENTION_KINDS for s, e in m.spans for i in range(s, e)}
    free = [w for w in case.word_spans if not covered.intersection(range(*w))]   # words no mention covers
    if not free or "Discarded" not in case.schema.types:
        return None
    root = next(n.id for n in g.nodes if n.kind == "Document")
    n = P.Node("n9999990", "Discarded", "boilerplate", (rng.choice(free),), origin="structural")
    e = P.Edge("e9999990", "Contains", root, n.id, (), origin="structural")
    return case.doc, P.dumps(P.Graph(g.doc_sha256, g.doc_len, g.nodes + (n,), g.edges + (e,)))


MUTATIONS: dict[str, dict] = {
    "V0": {
        "sha": edit(lambda o, rng: o.update(doc_sha256=hashlib.sha256(rng.randbytes(8)).hexdigest())),
        "len": edit(lambda o, rng: o.update(doc_len=o["doc_len"] + rng.choice((1, -1)))),
        "other_doc": m_v0_other_doc,
    },
    "V1": {
        "past_end": edit(set_span(("Fact", "Uncertainty", "Discarded", "Entity", "Sentence"),
                                  lambda s, e, rng: [s, 1_000_000 + rng.randint(0, 9)])),
        "empty": edit(set_span(("Fact", "Uncertainty", "Discarded", "Quantity"), lambda s, e, rng: [s, s])),
        "reversed": edit(set_span(("Fact", "Uncertainty", "Discarded"), lambda s, e, rng: [e, s])),
        "negative": edit(set_span(("Fact", "Uncertainty", "Discarded"), lambda s, e, rng: [-rng.randint(1, 5), e])),
        "huge": edit(set_span(("Fact", "Discarded"), lambda s, e, rng: [s, rng.choice((1 << 62, (1 << 63) - 1))])),
        "split_char": m_v1_split_char,
        "cue_past_end": m_v1_cue(lambda n: [n - 1, n + 2]),
        "cue_extremes": m_v1_cue(lambda n: [-(1 << 63), (1 << 63) - 1]),
        "section_past_end": m_v1_section_past_end,
    },
    "V2": {"cut_start": m_v2("start"), "cut_end": m_v2("end")},
    "V3": {
        "dup_node": edit(m_v3_dup_node), "bad_node": edit(m_v3_bad_node), "dup_edge": edit(m_v3_dup_edge),
        "bad_edge": edit(m_v3_bad_edge), "dangling": edit(m_v3_dangling),
    },
    "V4": {
        "two_documents": edit(m_v4_two_documents), "contains_origin": edit(m_v4_contains_origin),
        "two_parents": edit(m_v4_two_parents), "reparent": edit(m_v4_reparent), "orphan": edit(m_v4_orphan),
        "cycle": edit(m_v4_cycle), "document_spans": edit(m_v4_document_spans), "spanless": edit(m_v4_spanless),
        "outside_parent": m_v4_outside_parent, "entity_under_sentence": edit(m_v4_entity_under_sentence),
        "self_loop": edit(m_v4_self_loop),
        "section_outside_document": edit(m_v4_section_outside_document),
        "sentence_across_sections": edit(m_v4_sentence_across_sections),
        "mixed_sections": m_v4_mixed_sections,
        "overlapping_sections": edit(m_v4_overlapping_sections),
        "section_under_section": edit(m_v4_section_under_section),
    },
    "V5": {
        "unknown_type": m_v5_unknown_type,
        "unknown_kind": edit(m_v5_field("kind", ("Phrase", "Rule", "fact", "Query"), lambda n: n["kind"] != "Document")),
        "node_enum": edit(lambda o, rng: m_v5_field(rng.choice(("polarity", "modality", "origin")),
                                                    ("Inherit", "present", "guessed", "affirmed"))(o, rng)),
        "edge_enum": edit(m_v5_edge_enum),
        "rel": m_v5_rel,
        "swap": edit(m_v5_swap),
        "functional": m_v5_functional,
        "section_type": m_v5_section_type,
        **ESCAPED_TYPES,
    },
    "V6": {"extracted_no_cue": edit(m_v6("extracted")), "inferred_with_cue": edit(m_v6("inferred"))},
    "V7": {
        "mag": edit(m_v7_value("quantity", _bump_mag)),
        "unit": edit(m_v7_value("quantity", lambda v, rng: v.update(unit="mg_per_dl" if v["unit"] != "mg_per_dl" else "ms"))),
        "date": edit(m_v7_value("date", _bump_date)),
        "duration": edit(m_v7_value("duration", lambda v, rng: v.update(n=str(int(v["n"]) + 1)))),
        "value_on_fact": edit(m_v7_value_on_fact),
        "missing": edit(m_v7_missing),
        "two_spans": edit(m_v7_two_spans),
        "reread": m_v7_reread,
    },
    "V8": V8_SMALL,
    "V9": {"drop_leaf": m_v9_drop_leaf, "add_discarded": m_v9_add_discarded},
    "V10": V10,
}


# ---------------------------------------------------------------------------------------
# The corpus
# ---------------------------------------------------------------------------------------

@dataclass
class Item:
    schema: str
    label: str          # "valid" or "<check>:<class>"
    doc: bytes
    raw: bytes
    atom: str


def atom_for(rng: random.Random, i: int) -> str:
    return rng.choice(("C0", "c0), evil(x", "", "0c")) if rng.random() < 0.02 else f"c{i}"


def make_corpus(seed: int, per_schema: int, heavy: int = 1) -> list[Item]:
    """``per_schema`` graphs per schema, half valid and half mutated, plus ``heavy``
    cases of each expensive V8 class (oversize graph, too many nodes, oversize document)
    per schema. Deterministic in ``seed``."""
    rng = random.Random(seed)
    items: list[Item] = []
    checks = sorted(MUTATIONS, key=lambda c: int(c[1:]))
    for name in SCHEMA_NAMES:
        schema = load_schema(name)
        i = 0
        for k in range(per_schema):
            case = make_case(rng, schema)
            if k % 2 == 0:
                items.append(Item(name, "valid", case.doc, case.raw, atom_for(rng, i)))
            else:
                for attempt in range(50):             # draw until a class applies to this graph
                    check = checks[(k // 2 + attempt // 4) % len(checks)]
                    cls = rng.choice(sorted(MUTATIONS[check]))
                    out = MUTATIONS[check][cls](rng, case)
                    if out is not None:
                        items.append(Item(name, f"{check}:{cls}", out[0], out[1], atom_for(rng, i)))
                        break
            i += 1
        for cls, fn in sorted(V8_HEAVY.items()):
            for _ in range(heavy):
                doc = make_document(rng)
                g = make_graph(rng, doc, schema)
                case = Case(doc.data, g, P.dumps(g), schema, [], [])
                d, r = fn(rng, case)
                items.append(Item(name, f"V8:{cls}", d, r, "c0"))
    return items


def batch_line(item: Item) -> str:
    """The ``pgraph batch`` input line. The graph travels as a JSON string, so its UTF-8
    bytes are exactly the PG-JSON input; bytes that are not UTF-8 travel as hex."""
    line = {"doc_hex": item.doc.hex(), "atom": item.atom}
    try:
        line["graph"] = item.raw.decode("utf-8")
    except UnicodeDecodeError:
        line["graph_hex"] = item.raw.hex()
    return json.dumps(line, ensure_ascii=True)


# ---------------------------------------------------------------------------------------
# The Python side and the comparison
# ---------------------------------------------------------------------------------------

FIELDS = ("ok", "codes", "unaccounted", "rewrite", "canonical", "digest", "atom_ok", "lowered", "cmp")


def python_result(item: Item, schema: P.Schema) -> dict:
    """The reference's answer, in the shape of a ``pgraph batch`` output line."""
    rep = V.verify(item.raw, item.doc, schema)
    try:
        rewrite = P.dumps(P.loads(item.raw)).decode("ascii")
    except Exception:                          # PGError, or ValueError from an id with no number
        rewrite = None
    atom_ok = bool(P.WORD.fullmatch(item.atom))
    lowered = cmp = None
    if rep.ok and atom_ok:
        lowered = L.lower(rep.verified, item.atom)
        cmp = C.lower_cmp(item.atom, C.compare(rep.verified))
    return {"ok": rep.ok, "codes": sorted(rep.checks_failed(), key=lambda c: int(c[1:])),
            "unaccounted": rep.unaccounted_bytes, "rewrite": rewrite,
            "canonical": item.raw.decode("ascii") if rep.ok else None,
            "digest": rep.verified.digest if rep.ok else None, "atom_ok": atom_ok, "lowered": lowered, "cmp": cmp}


def differing_fields(py: dict, rs: dict) -> list[str]:
    return [f for f in FIELDS if py.get(f) != rs.get(f)]


def aimed_check_fired(item: Item, py: dict) -> bool:
    """Did the reference report what the case was built for? A valid graph and a V9 case
    (a measure, never a gate) must pass; any other case must fail its aimed-at check."""
    group = item.label.split(":")[0]
    return py["ok"] if group in ("valid", "V9") else group in py["codes"]


def summarize(items: list[Item], py: list[dict], rs: list[dict]) -> dict:
    """Counts only: per aimed-at check (with how often Python reported that check, so the
    labels are measured rather than assumed), per mutation class, per field."""
    per_check: dict[str, Counter] = {}
    per_class: dict[str, Counter] = {}
    per_field: Counter = Counter()
    py_codes: Counter = Counter()
    facts: Counter = Counter()
    for item, p, r in zip(items, py, rs, strict=True):
        diff = differing_fields(p, r)
        group = item.label.split(":")[0]
        for table, key in ((per_check, group), (per_class, f"{item.schema}/{item.label}")):
            c = table.setdefault(key, Counter())
            c["cases"] += 1
            c["agree" if not diff else "disagree"] += 1
        per_check[group]["aimed_check_fired"] += aimed_check_fired(item, p)
        per_field.update(diff)
        py_codes.update(p["codes"])
        if p["ok"]:
            facts["valid_graphs"] += 1
            facts["lowered_lines"] += len(p["lowered"] or ())
            facts["cmp_lines"] += len(p["cmp"] or ())
    order = ["valid", *CHECKS]

    def table(t, *extra):
        return {k: {f: t[k][f] for f in ("cases", "agree", "disagree", *extra)} for k in t}

    checks = table(per_check, "aimed_check_fired")
    return {
        "graphs": len(items),
        "agree": sum(1 for p, r in zip(py, rs, strict=True) if not differing_fields(p, r)),
        "disagree": sum(1 for p, r in zip(py, rs, strict=True) if differing_fields(p, r)),
        "per_check": {k: checks[k] for k in order if k in checks},
        "per_class": dict(sorted(table(per_class).items())),
        "disagreeing_fields": dict(sorted(per_field.items())),
        "python_codes": {c: py_codes[c] for c in CHECKS if py_codes[c]},
        "facts_compared": dict(sorted(facts.items())),
    }


# ---------------------------------------------------------------------------------------
# Running pgraph (host services)
# ---------------------------------------------------------------------------------------

def run_batch(pgraph: str, schema_name: str, lines: list[str], workdir: str) -> tuple[list[dict], float]:
    """Run ``pgraph batch`` over ``lines``; returns the parsed results and the seconds taken."""
    src = os.path.join(workdir, f"{schema_name}.in.jsonl")
    dst = os.path.join(workdir, f"{schema_name}.out.jsonl")
    with open(src, "w", encoding="ascii") as fh:
        fh.writelines(line + "\n" for line in lines)
    t = time.perf_counter()
    with open(src, "rb") as fin, open(dst, "wb") as fout:
        proc = subprocess.run([pgraph, "batch", "--schema", os.path.join(HERE, "schemas", f"{schema_name}.json")],
                              stdin=fin, stdout=fout, stderr=subprocess.PIPE, check=False)
    seconds = time.perf_counter() - t
    if proc.returncode not in (0, 1):
        raise RuntimeError(f"pgraph batch failed ({proc.returncode}): {proc.stderr.decode(errors='replace')[:500]}")
    with open(dst, encoding="utf-8") as fh:
        out = [json.loads(line) for line in fh]
    if len(out) != len(lines):
        raise RuntimeError(f"pgraph batch wrote {len(out)} lines for {len(lines)}")
    return out, seconds


def safe_target_dir(path: str | None) -> str:
    """The cargo target directory for ``--build``. The binaries built there are then
    run, so no one else may be able to write it: a fixed name in a shared ``/tmp`` would
    let another local user plant a ``pgraph`` that this script executes. With no
    ``path`` this is a fresh ``mkdtemp`` (mode 700, unpredictable name). A given ``path``
    must be a real directory (not a symlink), owned by this user, and not writable by
    group or others; otherwise the script refuses it."""
    if path is None:
        return tempfile.mkdtemp(prefix="pg3-target-")
    st = os.lstat(path)
    if stat.S_ISLNK(st.st_mode) or not stat.S_ISDIR(st.st_mode):
        raise SystemExit(f"--target-dir {path}: not a plain directory")
    if os.name == "posix" and (st.st_uid != os.getuid() or st.st_mode & 0o022):
        raise SystemExit(f"--target-dir {path}: must be owned by you and not group- or world-writable")
    return path


def build(target_dir: str, runner=subprocess.run) -> tuple[str, str]:
    """Build the release binary and the negative-control binary; returns their paths.

    ``runner`` is the process runner (tests inject a recording fake
    instead of patching ``subprocess.run``, CI-S16 R2).
    """
    paths = []
    for sub, features in (("main", []), ("control", ["--features", "control-skip-v5"])):
        tdir = os.path.join(target_dir, sub)
        runner(["cargo", "build", "--release", "--locked", "--manifest-path", os.path.join(CRATE, "Cargo.toml"),
                "--bin", "pgraph", "--target-dir", tdir, *features], check=True)
        paths.append(os.path.join(tdir, "release", "pgraph.exe" if os.name == "nt" else "pgraph"))
    return paths[0], paths[1]


def crosscheck(items: list[Item], pgraph: str, control: str | None, workdir: str) -> tuple[dict, dict]:
    """Run everything; returns (results, timings)."""
    schemas = {name: load_schema(name) for name in SCHEMA_NAMES}
    t = time.perf_counter()
    py = [python_result(item, schemas[item.schema]) for item in items]
    timings = {"python_seconds": time.perf_counter() - t}
    results: dict = {}
    for tag, binary in (("rust", pgraph), ("control", control)):
        if binary is None:
            continue
        rs: list[dict] = [{}] * len(items)
        seconds = 0.0
        for name in SCHEMA_NAMES:
            idx = [i for i, it in enumerate(items) if it.schema == name]
            out, s = run_batch(binary, name, [batch_line(items[i]) for i in idx], workdir)
            seconds += s
            for i, r in zip(idx, out, strict=True):
                rs[i] = r
        timings[f"{tag}_seconds"] = seconds
        results[tag] = summarize(items, py, rs)
    return results, timings


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--pgraph", help="the pgraph executable (release build)")
    ap.add_argument("--control", help="the pgraph executable built with --features control-skip-v5")
    ap.add_argument("--build", action="store_true", help="build both with cargo into --target-dir first")
    ap.add_argument("--target-dir", help="cargo target dir for --build: a directory you own that no one "
                    "else can write (default: a fresh private temporary directory)")
    ap.add_argument("--seed", type=int, default=20261218)
    ap.add_argument("--per-schema", type=int, default=12000)
    ap.add_argument("--heavy", type=int, default=2)
    ap.add_argument("--out", help="results JSON (counts only)")
    a = ap.parse_args(argv)
    if a.build:
        a.pgraph, a.control = build(safe_target_dir(a.target_dir))
    if not a.pgraph or not a.control:
        ap.error("give --pgraph and --control, or --build")
    items = make_corpus(a.seed, a.per_schema, a.heavy)
    with tempfile.TemporaryDirectory() as workdir:
        results, timings = crosscheck(items, a.pgraph, a.control, workdir)
    labels = Counter(item.label.split(":")[0] for item in items)
    doc = {
        "experiment": "ADJ110 PG-3: Rust pgraph against the Python reference",
        "seed": a.seed, "per_schema": a.per_schema, "heavy": a.heavy, "schemas": list(SCHEMA_NAMES),
        "corpus": {"graphs": len(items), "valid": labels["valid"], "mutated": len(items) - labels["valid"],
                   "by_schema": dict(sorted(Counter(i.schema for i in items).items())),
                   "classes": len({i.label for i in items if i.label != "valid"})},
        "rust": results["rust"],
        "control": {"feature": "control-skip-v5", **{k: results["control"][k] for k in
                                                      ("graphs", "agree", "disagree", "per_check", "disagreeing_fields")}},
    }
    text = json.dumps(doc, indent=1) + "\n"
    if a.out:
        with open(a.out, "w", encoding="utf-8", newline="\n") as fh:
            fh.write(text)
    n = len(items)
    print(f"graphs {n}: rust agrees on {results['rust']['agree']}, disagrees on {results['rust']['disagree']}; "
          f"control disagrees on {results['control']['disagree']}")
    print(f"throughput (one core): python {n / timings['python_seconds']:.0f} graphs/s (verify+lower+compare in "
          f"process), rust {n / timings['rust_seconds']:.0f} graphs/s (pgraph batch, including JSON-lines I/O)")
    return 0 if results["rust"]["disagree"] == 0 and results["control"]["disagree"] > 0 else 1


if __name__ == "__main__":
    sys.exit(main())
