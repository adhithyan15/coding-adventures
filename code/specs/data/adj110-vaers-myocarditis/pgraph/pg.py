"""pg.py -- the provenance graph (PG) and its canonical serialization, PG-JSON.

This is PG-1 of ADJ-PROVENANCE-GRAPH (code/specs/ADJ-PROVENANCE-GRAPH.md, sections 3
and 5). A PG is a graph over one document ``D``, a byte string. Every node and edge
points back into ``D`` by byte offsets. That is how an answer cites its sources.

The picture
-----------
A simple fact is the flattest possible graph::

    n0 Document ──Contains──▶ n1 Sentence ──Contains──▶ n2 Fact(type=hospitalised)
                                bytes [0, 41)              bytes [12, 20) "admitted"

Specialised text adds value nodes and semantic edges. The format stays the same::

    n2 Fact(troponin_test) ──result_of──▶ n3 Quantity(0.04 ng_per_ml)   cue "was"
    n4 Quantity(0.03 ng_per_ml) ──limit_of──▶ n2                           cue "ref <"

A document made of several fields (a VAERS report's narrative, lab data, history and
current illness; ADJ110 5.3) adds one level, the ``Section`` (PG-1.1). Its span is the
field's bytes; the header line before it belongs to no node::

    bytes  "SYMPTOM_TEXT:\\n" "Chest pain." "\\n\\nLAB_DATA:\\n" "Troponin 2.3 ng/mL." "\\n"
            header           field         header           field                 end

    n0 Document ─▶ n1 Section(symptom_text) ─▶ n2 Sentence ─▶ n3 Fact(chest_pain)
               └─▶ n4 Section(lab_data)     ─▶ n5 Sentence ─▶ n6 Fact(troponin_test) ...

What this module does and does not do
-------------------------------------
* It defines the record types (``Node``, ``Edge``, ``Graph``), the task ``Schema``
  (closed vocabularies) and the ``Limits``.
* ``dumps`` writes the canonical bytes. ``loads`` reads PG-JSON **as untrusted input**:
  graphs can come from an LLM arm or a teacher model, so the size limit and the
  nesting-depth limit are checked on the raw bytes *before* ``json.loads`` runs
  (V8), and the parsed structure is checked field by field before any ``Node`` exists.
* It does not judge a graph against its document. That is ``verify.py`` (V0-V10).

Canonical form (spec 5)
-----------------------
UTF-8, sorted keys, no whitespace, integers for offsets, no floats anywhere. Nodes are
sorted by ``(first span start, first span end, id number)``, with span-less nodes
(the Document and synthesized Entity nodes) first; edges by id number. Optional fields
(``value``, ``score``) are omitted when absent, never written as ``null``. So one graph
has exactly one byte string, and its sha256 is the graph's digest.

Ids are ``n<k>`` for nodes and ``e<k>`` for edges (``k`` a decimal number without
leading zeros). That keeps them safe as Adj-Lang atoms when lowered (lower.py) and
gives a numeric order.

No free document text appears in PG-JSON: only offsets, ids, closed-vocabulary words
and parsed values. The parsed values are themselves content from the document in
normalised form: dates (a vaccination or admission date is an identifier under HIPAA)
and lab magnitudes. So PG-JSON is sensitive. A narrative's graph is per-report output,
written through ``open_private`` and never committed.
"""

from __future__ import annotations

import hashlib
import json
import re
from dataclasses import dataclass, field
from typing import Any

# ---------------------------------------------------------------------------------------
# Closed vocabularies shared by every task (adjudication-ir's enums, spec 3.2-3.3)
# ---------------------------------------------------------------------------------------

#: adjudication-ir NodeKind values a PG may use. ``Section`` (PG-1.1) is one field of a
#: multi-field document, such as a VAERS report's ``LAB_DATA``: Document -> Section ->
#: Sentence -> mention. Like a Sentence it is structural: it carries a span (the field's
#: bytes, never its header line), but it is not a mention, so V2 does not test its
#: edges for word boundaries and V9 does not count its bytes as accounted for.
KINDS = ("Document", "Section", "Sentence", "Fact", "Quantity", "TimeRef", "Entity", "Uncertainty", "Discarded")
#: Mention kinds: nodes the extractor emits over bytes (V2 and V9 read these).
MENTION_KINDS = frozenset({"Fact", "Quantity", "TimeRef", "Entity", "Uncertainty", "Discarded"})
#: Kinds whose spans must sit on word boundaries (V2: fragments are errors).
WORD_KINDS = frozenset({"Fact", "Quantity", "TimeRef"})
#: Kinds that carry a parsed value (V7).
VALUE_KINDS = frozenset({"Quantity", "TimeRef"})
#: IR Polarity without ``Inherit`` (an edge may not inherit, and a PG node states its own).
POLARITIES = ("Affirmed", "Denied", "Uncertain")
#: IR Modality without ``Inherit``.
MODALITIES = ("Present", "Past", "Future", "Hypothetical", "FamilyHistory", "RuledOut", "Conditional")
#: How a node or edge was made (spec 3.3).
ORIGINS = ("extracted", "structural", "inferred")
#: adjudication-ir EdgeRelation names usable as ``rel``. Any other ``rel`` is a task
#: relation (IR: ``Refers`` plus ``metadata["adj.rel"]``) and must be snake_case.
IR_RELATIONS = ("Contains", "Before", "After", "During", "SameAs", "Refers")

NODE_ID = re.compile(r"n(0|[1-9][0-9]{0,6})")
EDGE_ID = re.compile(r"e(0|[1-9][0-9]{0,6})")
WORD = re.compile(r"[a-z][a-z0-9_]{0,63}")          # a task type, task relation or unit
SHA256 = re.compile(r"[0-9a-f]{64}")
DECIMAL = re.compile(r"(0|[1-9][0-9]{0,11})(\.[0-9]{1,12})?")
SCORE = re.compile(r"0|1|0\.[0-9]{0,5}[1-9]")       # no trailing zeros: one spelling per score
ID_DIGITS = re.compile(r"[0-9]+")                   # the number in an id, for ordering (see id_number)

#: Every integer in PG-JSON fits a signed 64-bit word. Offsets past it cannot be inside
#: any document, and the Rust implementation (PG-3) reads integers as ``i64``; a bigger
#: integer is refused at parse time (V8) by both, so they agree on every input.
INT_MIN, INT_MAX = -(1 << 63), (1 << 63) - 1

NODE_KEYS = frozenset({"id", "kind", "type", "spans", "polarity", "modality", "origin"})
NODE_OPTIONAL = frozenset({"value", "score"})
EDGE_KEYS = frozenset({"id", "rel", "from", "to", "cue_spans", "polarity", "modality", "origin"})
TOP_KEYS = frozenset({"pg", "doc_sha256", "doc_len", "nodes", "edges"})
VALUE_SHAPES = {
    "quantity": frozenset({"t", "mag", "unit"}),
    "date": frozenset({"t", "y", "m", "d"}),
    "duration": frozenset({"t", "n", "unit"}),
}


class PGError(ValueError):
    """A graph failed a check. ``check`` names it (``"V8"``, ``"V5"``, ...)."""

    def __init__(self, check: str, message: str):
        super().__init__(f"{check}: {message}")
        self.check = check
        self.message = message


# ---------------------------------------------------------------------------------------
# Limits (V8) and the task schema (V5)
# ---------------------------------------------------------------------------------------

@dataclass(frozen=True)
class Limits:
    """Caps fixed per task, enforced on untrusted input. The defaults suit a VAERS
    narrative (median 576 bytes, max 28,928 in 2021; README 3) with room to spare."""

    max_bytes: int = 4 << 20          # PG-JSON size, checked before parsing
    max_depth: int = 6                # bracket nesting; a valid PG needs 5
    max_spans: int = 16               # spans per node, cue spans per edge
    max_str: int = 80                 # any string value
    max_doc: int = 1 << 20            # document length
    n_max: int = 20000                # nodes per document
    e_max: int = 40000                # edges per document


SCHEMA_MAX_BYTES = 1 << 20     # a schema file; the Rust reader has the same caps
SCHEMA_MAX_DEPTH = 8
# Size caps on a schema (PG-3 security review), the Rust crate's too, far above the real
# schemas (adj109: 16 type words, 4 relations, 54 pairs, 3 groups; adj110: 62, 8, 381, 3).
SCHEMA_MAX_TYPE_WORDS = 4096
SCHEMA_MAX_RELATIONS = 1024
SCHEMA_MAX_RELATION_PAIRS = 65536
SCHEMA_MAX_FUNCTIONAL_GROUPS = 64


@dataclass(frozen=True)
class Schema:
    """A task's closed vocabulary.

    ``types[kind]`` lists the ``type`` words allowed on nodes of that kind. Type words
    must be distinct across kinds, so a node's type alone tells its kind; lowering
    relies on that (``node/6`` carries the type, not the kind).

    ``rels[rel]`` lists the allowed ``(from_type, to_type)`` pairs for each non-
    ``Contains`` relation. ``Contains`` is checked structurally by V4 instead.

    ``functional`` lists groups of relations of which a node may have at most one
    outgoing edge in total: an attribute with one value, such as timing (``Before`` or
    ``After``, not both). A view reading the attribute is then a function, not a guess.
    The groups are non-empty and disjoint, so each relation is in at most one group
    (``group_of``) and V5 counts single-valued edges in one walk over the edges.

    Sizes are capped (``SCHEMA_MAX_*``), so no schema can make V5 slow.
    """

    name: str
    types: dict[str, frozenset[str]]
    rels: dict[str, frozenset[tuple[str, str]]]
    functional: tuple[frozenset[str], ...] = ()
    #: relation -> index of its functional group; derived, so not compared.
    group_of: dict[str, int] = field(init=False, repr=False, compare=False)

    def __post_init__(self):
        if not WORD.fullmatch(self.name):
            raise ValueError(f"schema name {self.name!r} is not a lowercase word")
        for what, n, cap in (("type words", sum(len(w) for w in self.types.values()), SCHEMA_MAX_TYPE_WORDS),
                             ("relations", len(self.rels), SCHEMA_MAX_RELATIONS),
                             ("relation pairs", sum(len(p) for p in self.rels.values()), SCHEMA_MAX_RELATION_PAIRS),
                             ("functional groups", len(self.functional), SCHEMA_MAX_FUNCTIONAL_GROUPS)):
            if n > cap:
                raise ValueError(f"schema {self.name}: {n} {what}; at most {cap} are allowed")
        seen: dict[str, str] = {}
        for kind, words in self.types.items():
            if kind not in KINDS:
                raise ValueError(f"schema {self.name}: unknown kind {kind}")
            for w in words:
                if not WORD.fullmatch(w):
                    raise ValueError(f"schema {self.name}: type {w!r} is not a lowercase word")
                if w in seen:
                    raise ValueError(f"schema {self.name}: type {w} is used by both {seen[w]} and {kind}")
                seen[w] = kind
        lowered_ir = {_snake(r) for r in IR_RELATIONS}
        for rel in self.rels:
            if rel == "Contains":
                raise ValueError(f"schema {self.name}: Contains is structural (V4), not a schema relation")
            if rel not in IR_RELATIONS and (not WORD.fullmatch(rel) or rel in lowered_ir):
                raise ValueError(f"schema {self.name}: relation {rel!r} is neither an IR relation nor a free word")
        group_of: dict[str, int] = {}
        for i, group in enumerate(self.functional):
            if not group:
                raise ValueError(f"schema {self.name}: functional group {i} is empty")
            for rel in sorted(group):
                if rel not in self.rels:
                    raise ValueError(f"schema {self.name}: functional relation {rel} is not in rels")
                if rel in group_of:
                    raise ValueError(f"schema {self.name}: functional relation {rel} is in groups {group_of[rel]} "
                                     f"and {i}; groups must be disjoint")
                group_of[rel] = i
        object.__setattr__(self, "group_of", group_of)

    def kind_of(self, type_word: str) -> str | None:
        for kind, words in self.types.items():
            if type_word in words:
                return kind
        return None

    # -- the schema file (PG-3, spec 10.1) ------------------------------------------------
    #
    # A task schema is written once as JSON and read by both implementations, so neither
    # keeps its own copy. ``to_json`` writes one canonical text (sorted, one relation pair
    # per line, so a diff of a schema change reads as a list of pairs); ``from_json`` reads
    # it strictly and runs the same checks as the constructor:
    #
    #     {"name": "adj110",
    #      "types": {"Fact": ["chest_pain", ...], ...},
    #      "rels": {"result_of": [["result_value", "troponin_test"], ...], ...},
    #      "functional": [["about_subject"], ["result_of"], ["limit_of"]]}

    def to_json(self) -> str:
        def words(ws) -> str:
            return "[" + ", ".join(json.dumps(w) for w in sorted(ws)) + "]"

        lines = ["{", f' "name": {json.dumps(self.name)},', ' "types": {']
        kinds = sorted(self.types)
        lines += [f"  {json.dumps(k)}: {words(self.types[k])}{',' if i < len(kinds) - 1 else ''}"
                  for i, k in enumerate(kinds)]
        lines += [" },", ' "rels": {']
        rels = sorted(self.rels)
        for i, r in enumerate(rels):
            pairs = sorted(self.rels[r])
            lines.append(f"  {json.dumps(r)}: [")
            lines += [f"   [{json.dumps(a)}, {json.dumps(b)}]{',' if j < len(pairs) - 1 else ''}"
                      for j, (a, b) in enumerate(pairs)]
            lines.append(f"  ]{',' if i < len(rels) - 1 else ''}")
        lines += [" },", f' "functional": [{", ".join(words(g) for g in self.functional)}]', "}"]
        return "\n".join(lines) + "\n"

    @staticmethod
    def from_json(text: str) -> Schema:
        """Read a schema file. Raises ``ValueError`` on anything but exactly the shape
        ``to_json`` writes (whitespace aside): unknown or missing keys, duplicate keys or
        list entries, non-string words, or a schema the constructor refuses."""
        def no_dups(pairs):
            keys = [k for k, _ in pairs]
            if len(set(keys)) != len(keys):
                raise ValueError("schema file: duplicate key")
            return dict(pairs)

        def strings(x, what: str) -> list[str]:
            if not isinstance(x, list) or not all(isinstance(w, str) for w in x) or len(set(x)) != len(x):
                raise ValueError(f"schema file: {what} must be a list of distinct strings")
            return x

        # The same caps as the Rust reader (1 MiB, nesting 8), checked before parsing, so
        # a hostile file cannot reach a RecursionError; every failure is a ValueError.
        try:
            raw = text.encode("utf-8")
        except UnicodeError as e:
            raise ValueError("schema file: not UTF-8 text") from e
        if len(raw) > SCHEMA_MAX_BYTES or nesting_depth(raw, SCHEMA_MAX_DEPTH) > SCHEMA_MAX_DEPTH:
            raise ValueError("schema file: over the size or nesting cap")
        obj = json.loads(text, object_pairs_hook=no_dups, parse_float=_reject_float, parse_constant=_reject_constant)
        try:                                   # a lone surrogate escape (\ud800): Rust refuses it too
            json.dumps(obj, ensure_ascii=False).encode("utf-8")
        except UnicodeError as e:
            raise ValueError("schema file: a string is not valid Unicode") from e
        if not isinstance(obj, dict) or set(obj) != {"name", "types", "rels", "functional"}:
            raise ValueError("schema file: the keys are name, types, rels and functional")
        if not isinstance(obj["name"], str) or not isinstance(obj["types"], dict) or not isinstance(obj["rels"], dict) \
                or not isinstance(obj["functional"], list):
            raise ValueError("schema file: name is a string, types and rels are objects, functional is a list")
        types = {k: frozenset(strings(v, f"types[{k}]")) for k, v in obj["types"].items()}
        rels = {}
        for r, pairs in obj["rels"].items():
            if not isinstance(pairs, list):
                raise ValueError(f"schema file: rels[{r}] must be a list of pairs")
            got = [tuple(p) if isinstance(p, list) else () for p in pairs]
            if any(len(p) != 2 or not all(isinstance(w, str) for w in p) for p in got) or len(set(got)) != len(got):
                raise ValueError(f"schema file: rels[{r}] must be distinct [from_type, to_type] pairs")
            rels[r] = frozenset(got)
        functional = tuple(frozenset(strings(g, "a functional group")) for g in obj["functional"])
        return Schema(name=obj["name"], types=types, rels=rels, functional=functional)


def id_number(ident: str) -> int:
    """The ``k`` of an id ``n<k>`` or ``e<k>``, the numeric part of the canonical order.

    Only ASCII digits count, leading zeros allowed (``n05`` sorts as 5; V3 rejects it
    separately). Anything else raises ``ValueError``, and ``dumps`` then has no canonical
    form, so V10 fails. (PG-1 used ``int(id[1:])``, which also accepts signs, spaces,
    underscores and non-ASCII decimal digits. That changed only which
    already-invalid graphs also failed V10, but no second implementation could match
    it without Python's Unicode tables, so PG-3 pinned the rule down.)

        id       id_number
        -------  -----------------
        n12      12
        e0       0
        n05      5
        n        ValueError
        n-1      ValueError
    """
    digits = ident[1:]
    if not ID_DIGITS.fullmatch(digits):
        raise ValueError(f"id {ident!r} has no decimal number")
    return int(digits)


def _snake(name: str) -> str:
    """``FamilyHistory`` -> ``family_history``: the Adj-Lang atom for an IR name."""
    return re.sub(r"(?<!^)([A-Z])", r"_\1", name).lower()


# ---------------------------------------------------------------------------------------
# The records
# ---------------------------------------------------------------------------------------

Span = tuple[int, int]


@dataclass(frozen=True)
class Node:
    id: str
    kind: str
    type: str
    spans: tuple[Span, ...]
    polarity: str = "Affirmed"
    modality: str = "Present"
    origin: str = "extracted"
    value: dict | None = None        # a VALUE_SHAPES dict, for Quantity and TimeRef
    score: str | None = None         # a decimal string in [0, 1]; informational

    def sort_key(self) -> tuple:
        first = self.spans[0] if self.spans else (-1, -1)
        return (first[0], first[1], id_number(self.id))


@dataclass(frozen=True)
class Edge:
    id: str
    rel: str
    src: str                          # "from" in PG-JSON (a Python keyword here)
    dst: str                          # "to"
    cue_spans: tuple[Span, ...] = ()
    polarity: str = "Affirmed"
    modality: str = "Present"
    origin: str = "extracted"


@dataclass(frozen=True)
class Graph:
    doc_sha256: str
    doc_len: int
    nodes: tuple[Node, ...]
    edges: tuple[Edge, ...] = field(default=())

    @staticmethod
    def for_document(doc: bytes, nodes, edges=()) -> Graph:
        return Graph(hashlib.sha256(doc).hexdigest(), len(doc), tuple(nodes), tuple(edges))


# ---------------------------------------------------------------------------------------
# Writing: Graph -> canonical bytes
# ---------------------------------------------------------------------------------------

def _node_obj(n: Node) -> dict:
    o: dict[str, Any] = {"id": n.id, "kind": n.kind, "type": n.type, "spans": [list(s) for s in n.spans],
                         "polarity": n.polarity, "modality": n.modality, "origin": n.origin}
    if n.value is not None:
        o["value"] = dict(n.value)
    if n.score is not None:
        o["score"] = n.score
    return o


def _edge_obj(e: Edge) -> dict:
    return {"id": e.id, "rel": e.rel, "from": e.src, "to": e.dst, "cue_spans": [list(s) for s in e.cue_spans],
            "polarity": e.polarity, "modality": e.modality, "origin": e.origin}


def dumps(g: Graph) -> bytes:
    """The canonical PG-JSON bytes of ``g`` (spec 5). Sorting happens here, so callers
    may build nodes in any order."""
    obj = {"pg": 1, "doc_sha256": g.doc_sha256, "doc_len": g.doc_len,
           "nodes": [_node_obj(n) for n in sorted(g.nodes, key=Node.sort_key)],
           "edges": [_edge_obj(e) for e in sorted(g.edges, key=lambda e: id_number(e.id))]}
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=True,
                      allow_nan=False).encode("ascii")


def digest(canonical: bytes) -> str:
    return hashlib.sha256(canonical).hexdigest()


# ---------------------------------------------------------------------------------------
# Reading: untrusted bytes -> Graph, limits first (V8)
# ---------------------------------------------------------------------------------------

def nesting_depth(raw: bytes, cap: int) -> int:
    """The deepest ``[``/``{`` nesting in ``raw``, scanning bytes and skipping string
    contents (with backslash escapes). Stops early and returns ``cap + 1`` once the cap
    is passed, so a 4 MB run of ``[`` costs one linear scan, not a recursive parse.

        raw                         depth
        --------------------------  -----
        {"a":1}                     1
        {"a":[[1]]}                 3
        {"a":"[[[["}                1     (brackets inside a string do not count)
    """
    depth = deepest = 0
    in_str = esc = False
    for b in raw:
        if in_str:
            if esc:
                esc = False
            elif b == 0x5C:           # backslash
                esc = True
            elif b == 0x22:           # closing quote
                in_str = False
        elif b == 0x22:
            in_str = True
        elif b in (0x5B, 0x7B):       # [ {
            depth += 1
            if depth > deepest:
                deepest = depth
                if deepest > cap:
                    return cap + 1
        elif b in (0x5D, 0x7D):       # ] }
            depth -= 1
    return deepest


def _no_duplicates(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise PGError("V8", f"duplicate key {k!r}")
        d[k] = v
    return d


def _reject_float(s):
    raise PGError("V8", "floats are not allowed in PG-JSON (offsets are integers, magnitudes are strings)")


def _reject_constant(s):
    raise PGError("V8", f"constant {s} is not allowed")


def _bounded_int(s: str) -> int:
    """``json.loads``'s integer hook: an integer outside ``[INT_MIN, INT_MAX]`` is V8."""
    v = int(s)
    if not INT_MIN <= v <= INT_MAX:
        raise PGError("V8", "an integer outside the signed 64-bit range")
    return v


def _is_int(x) -> bool:
    return isinstance(x, int) and not isinstance(x, bool)


def _str(x, lim: Limits, what: str) -> str:
    if not isinstance(x, str):
        raise PGError("V8", f"{what} must be a string")
    if len(x) > lim.max_str:
        raise PGError("V8", f"{what} is longer than {lim.max_str} characters")
    try:
        x.encode("utf-8")
    except UnicodeEncodeError:
        # json.loads turns an escaped lone surrogate ("\\ud800") into a str that is not
        # Unicode text. PG-JSON is UTF-8, so such a string is malformed input (PG-3).
        raise PGError("V8", f"{what} is not Unicode text (a lone surrogate escape)") from None
    return x


def _spans(x, lim: Limits, what: str) -> tuple[Span, ...]:
    if not isinstance(x, list):
        raise PGError("V8", f"{what} must be a list")
    if len(x) > lim.max_spans:
        raise PGError("V8", f"{what} has more than {lim.max_spans} spans")
    out = []
    for s in x:
        if not (isinstance(s, list) and len(s) == 2 and _is_int(s[0]) and _is_int(s[1])):
            raise PGError("V8", f"{what}: a span is a list of two integers")
        out.append((s[0], s[1]))
    return tuple(out)


def _keys(o, required: frozenset, optional: frozenset, what: str) -> None:
    if not isinstance(o, dict):
        raise PGError("V8", f"{what} must be an object")
    missing = required - o.keys()
    extra = o.keys() - required - optional
    if missing or extra:
        raise PGError("V8", f"{what}: missing {sorted(missing)}, unexpected {sorted(extra)}")


def _value(x, lim: Limits) -> dict:
    if not isinstance(x, dict) or not isinstance(x.get("t"), str) or x["t"] not in VALUE_SHAPES:
        raise PGError("V8", "value must be an object with t in quantity/date/duration")
    _keys(x, VALUE_SHAPES[x["t"]], frozenset(), "value")
    if x["t"] == "date":
        if not all(_is_int(x[k]) for k in ("y", "m", "d")):
            raise PGError("V8", "date fields are integers")
    else:
        mag = _str(x["mag" if x["t"] == "quantity" else "n"], lim, "magnitude")
        if not DECIMAL.fullmatch(mag):
            raise PGError("V8", "a magnitude is an exact decimal string")
        _str(x["unit"], lim, "unit")
    return dict(x)


def loads(raw: bytes, lim: Limits = Limits()) -> Graph:
    """Parse untrusted PG-JSON. Raises ``PGError("V8", ...)`` for anything malformed or
    over a limit. The order matters: size, then depth, then ``json.loads``, then counts,
    then each field. Vocabulary and document checks are ``verify.py``'s."""
    if not isinstance(raw, bytes | bytearray):
        raise PGError("V8", "PG-JSON is bytes")
    if len(raw) > lim.max_bytes:
        raise PGError("V8", f"PG-JSON is {len(raw)} bytes, over the {lim.max_bytes} limit")
    if nesting_depth(raw, lim.max_depth) > lim.max_depth:
        raise PGError("V8", f"nesting deeper than {lim.max_depth}")
    try:
        text = bytes(raw).decode("utf-8")
        obj = json.loads(text, object_pairs_hook=_no_duplicates, parse_float=_reject_float,
                         parse_int=_bounded_int, parse_constant=_reject_constant)
    except PGError:
        raise
    except (UnicodeDecodeError, json.JSONDecodeError, ValueError) as e:
        raise PGError("V8", f"not JSON: {type(e).__name__}") from None
    _keys(obj, TOP_KEYS, frozenset(), "top level")
    if obj["pg"] != 1 or not _is_int(obj["pg"]):
        raise PGError("V8", "unknown PG-JSON version")
    if not isinstance(obj["doc_sha256"], str) or not SHA256.fullmatch(obj["doc_sha256"]):
        raise PGError("V8", "doc_sha256 must be 64 lowercase hex digits")
    if not _is_int(obj["doc_len"]) or not 0 <= obj["doc_len"] <= lim.max_doc:
        raise PGError("V8", f"doc_len must be an integer in [0, {lim.max_doc}]")
    if not isinstance(obj["nodes"], list) or not isinstance(obj["edges"], list):
        raise PGError("V8", "nodes and edges are lists")
    if len(obj["nodes"]) > lim.n_max or len(obj["edges"]) > lim.e_max:
        raise PGError("V8", f"over N_max={lim.n_max} nodes or E_max={lim.e_max} edges")
    nodes = []
    for i, o in enumerate(obj["nodes"]):
        _keys(o, NODE_KEYS, NODE_OPTIONAL, f"node {i}")
        score = o.get("score")
        if score is not None and not (isinstance(score, str) and SCORE.fullmatch(score)):
            raise PGError("V8", f"node {i}: score is a decimal string in [0, 1]")
        nodes.append(Node(id=_str(o["id"], lim, "id"), kind=_str(o["kind"], lim, "kind"),
                          type=_str(o["type"], lim, "type"), spans=_spans(o["spans"], lim, f"node {i} spans"),
                          polarity=_str(o["polarity"], lim, "polarity"), modality=_str(o["modality"], lim, "modality"),
                          origin=_str(o["origin"], lim, "origin"),
                          value=_value(o["value"], lim) if "value" in o else None, score=score))
    edges = []
    for i, o in enumerate(obj["edges"]):
        _keys(o, EDGE_KEYS, frozenset(), f"edge {i}")
        edges.append(Edge(id=_str(o["id"], lim, "id"), rel=_str(o["rel"], lim, "rel"),
                          src=_str(o["from"], lim, "from"), dst=_str(o["to"], lim, "to"),
                          cue_spans=_spans(o["cue_spans"], lim, f"edge {i} cue_spans"),
                          polarity=_str(o["polarity"], lim, "polarity"), modality=_str(o["modality"], lim, "modality"),
                          origin=_str(o["origin"], lim, "origin")))
    return Graph(obj["doc_sha256"], obj["doc_len"], tuple(nodes), tuple(edges))
