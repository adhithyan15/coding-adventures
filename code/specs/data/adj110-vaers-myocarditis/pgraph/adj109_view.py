"""adj109_view.py -- ADJ109's flat facts as the flattest graphs, and back (spec 3.1, 6.3).

ADJ109's rulebook reads one flat fact per mention::

    fact(Case, Id, Kind, Polarity, Subject, Timing, Setting)

In the graph path that record is spread over a mention node and up to three edges:

    flat field   graph form                                         default (no edge)
    -----------  -------------------------------------------------  -----------------
    Kind         the Fact node's type (death, hospitalised, ...)    --
    Polarity     the node's polarity: Affirmed / Denied / Uncertain --
                 (ADJ109 says affirmed / negated / uncertain)
    Subject      about_subject edge -> Entity(other_person or       patient
                 unknown_subject)
    Timing       Before / After edge -> Entity(vaccination)         unknown
    Setting      in_setting edge -> Entity(er_setting or            none
                 observation_setting)

The defaults are ADJ109's own (README 5.1): a mention is about the patient, of unknown
timing, with no special setting, unless a cue says otherwise. So the default needs no
edge, and the simplest report is exactly the flat tree ``Document -> Sentence -> Fact``.

``view`` reads a verified graph back into ADJ109 fact dicts. ``VIEW_ADJ`` (in
``adj109_view.adj``) is the same view written as Adj-Lang rules, so the unchanged
``seriousness.adj`` runs on the graph's lowered facts. PG-2 proves the two paths give
the same decisions on all 5,209 dev reports; ``from_flat`` is the converter it uses.
"""

from __future__ import annotations

import os

import pg as P
from verify import Verified

HERE = os.path.dirname(os.path.abspath(__file__))

#: ADJ109's mention kinds: the six criteria plus three non-criterion settings.
KINDS = ("death", "life_threatening", "hospitalised", "hospital_prolonged", "disability", "congenital_anomaly",
         "er_visit", "observation", "office_visit")
POLARITY = {"Affirmed": "affirmed", "Denied": "negated", "Uncertain": "uncertain"}
SUBJECT = {"other_person": "other", "unknown_subject": "unknown"}           # default: patient
TIMING = {"Before": "before_vaccination", "After": "after_vaccination"}      # default: unknown
SETTING = {"er_setting": "er", "observation_setting": "observation"}       # default: none

SCHEMA = P.Schema(
    name="adj109",
    types={"Document": frozenset({"document"}), "Sentence": frozenset({"sentence"}),
           "Fact": frozenset(KINDS),
           "Entity": frozenset({*SUBJECT, "vaccination", *SETTING})},
    rels={"about_subject": frozenset((k, s) for k in KINDS for s in SUBJECT),
          "Before": frozenset((k, "vaccination") for k in KINDS),
          "After": frozenset((k, "vaccination") for k in KINDS),
          "in_setting": frozenset((k, s) for k in KINDS for s in SETTING)},
    functional=(frozenset({"about_subject"}), frozenset({"Before", "After"}), frozenset({"in_setting"})),
)


def view(v: Verified) -> list[dict]:
    """The ADJ109 facts of a verified graph, in canonical node order. Each fact's
    ``span`` is its mention's single span; ``id`` is the node id (the key the Adj-Lang
    path uses)."""
    if not isinstance(v, Verified) or v.schema_name != SCHEMA.name:
        raise TypeError("view() takes a graph verified against the adj109 schema")
    g = v.graph
    types = {n.id: n.type for n in g.nodes}
    attr: dict[str, dict[str, str]] = {}
    for e in g.edges:
        a = attr.setdefault(e.src, {})
        if e.rel == "about_subject":
            a["subject"] = SUBJECT[types[e.dst]]
        elif e.rel in TIMING:
            a["timing"] = TIMING[e.rel]
        elif e.rel == "in_setting":
            a["setting"] = SETTING[types[e.dst]]
    out = []
    for n in sorted(g.nodes, key=P.Node.sort_key):
        if n.kind != "Fact":
            continue
        if len(n.spans) != 1:
            raise ValueError(f"node {n.id}: an ADJ109 mention has exactly one span")
        a = attr.get(n.id, {})
        out.append({"id": n.id, "kind": n.type, "polarity": POLARITY[n.polarity],
                    "subject": a.get("subject", "patient"), "timing": a.get("timing", "unknown"),
                    "setting": a.get("setting", "none"), "span": list(n.spans[0])})
    return out


def from_flat(doc: bytes, facts: list[dict], sentence_of, cue_of=None) -> P.Graph:
    """ADJ109 flat facts over ``doc`` -> the graph that ``view`` reads back unchanged.

    ``sentence_of(span) -> (start, end)`` gives the byte span of the sentence holding a
    mention (injected: ADJ109's segmenter in PG-2, a stub in tests). ``cue_of(fact,
    field) -> list of spans`` locates the cue bytes that set a non-default attribute;
    an edge with located cues is ``extracted``, one without is ``inferred`` (V6). The
    default is that nothing is located.

    Entity nodes are synthesized: one per type per document, span-less, hanging off
    the Document. They name a referent ("the vaccination", "another person"), not a
    place in the text; the cue spans on the edges carry the bytes.
    """
    rev_pol = {v: k for k, v in POLARITY.items()}
    rev_subj = {v: k for k, v in SUBJECT.items()}
    rev_time = {v: k for k, v in TIMING.items()}
    rev_set = {v: k for k, v in SETTING.items()}
    nodes: list[P.Node] = [P.Node("n0", "Document", "document", (), origin="structural")]
    edges: list[P.Edge] = []
    nid = eid = 0

    def new_node(**kw) -> str:
        nonlocal nid
        nid += 1
        nodes.append(P.Node(id=f"n{nid}", **kw))
        return f"n{nid}"

    def new_edge(rel, src, dst, origin, cues=()) -> None:
        nonlocal eid
        edges.append(P.Edge(f"e{eid}", rel, src, dst, tuple(cues), origin=origin))
        eid += 1

    sentences: dict[tuple[int, int], str] = {}
    entities: dict[str, str] = {}

    def entity(t: str) -> str:
        if t not in entities:
            entities[t] = new_node(kind="Entity", type=t, spans=(), origin="structural")
            new_edge("Contains", "n0", entities[t], "structural")
        return entities[t]

    for f in facts:
        span = (int(f["span"][0]), int(f["span"][1]))
        sent = tuple(sentence_of(span))
        if sent not in sentences:
            sentences[sent] = new_node(kind="Sentence", type="sentence", spans=(sent,), origin="structural")
            new_edge("Contains", "n0", sentences[sent], "structural")
        m = new_node(kind="Fact", type=f["kind"], spans=(span,), polarity=rev_pol[f["polarity"]])
        new_edge("Contains", sentences[sent], m, "structural")
        for field_name, value, rel_target in (
                ("subject", f["subject"], ("about_subject", rev_subj.get(f["subject"]))),
                ("timing", f["timing"], (rev_time.get(f["timing"]), "vaccination")),
                ("setting", f["setting"], ("in_setting", rev_set.get(f["setting"])))):
            rel, target = rel_target
            if rel is None or target is None:          # the default value: no edge
                continue
            cues = tuple(tuple(c) for c in (cue_of(f, field_name) if cue_of else ()))
            new_edge(rel, m, entity(target), "extracted" if cues else "inferred", cues)
    return P.Graph.for_document(doc, nodes, edges)


def view_rules() -> str:
    with open(os.path.join(HERE, "adj109_view.adj"), encoding="utf-8") as fh:
        return fh.read()
