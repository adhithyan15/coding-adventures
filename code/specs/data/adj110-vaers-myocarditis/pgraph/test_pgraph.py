"""Tests for PG-1: PG-JSON, the V0-V10 verifier (one negative control per check), the
value reader, lowering, and ADJ109's fact/7 view.

Fixture strings are short structural sentences written for the tests. They are test
inputs, not training data.

The optional Adj-Lang test runs only when ``ADJRUN`` names a built ``adjrun`` binary
(ADJ109's ``adjrun/``). It runs the real engine on the lowered graph plus the view
rules and ADJ109's unchanged rulebook. PG-2 does the same over all dev reports.
"""

from __future__ import annotations

import dataclasses
import itertools
import json
import os
import random
import subprocess
import sys

import pytest

HERE = os.path.dirname(os.path.abspath(__file__))
ADJ109 = os.path.join(HERE, "..", "..", "adj109-vaers-seriousness")
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(ADJ109, "rulebook"))

import adj109_view as A  # noqa: E402
import lower as L  # noqa: E402
import pg as P  # noqa: E402
import values as VAL  # noqa: E402
import verify as V  # noqa: E402

# ---------------------------------------------------------------------------------------
# A small myocarditis-shaped fixture with every node kind
# ---------------------------------------------------------------------------------------

DOC = b"Troponin was 0.04 ng/mL on 2021-05-03. Chest pain began 2 days later. Sent by fax."


def sp(word: bytes, doc: bytes = DOC, start: int = 0) -> tuple[int, int]:
    i = doc.index(word, start)
    return (i, i + len(word))


SCHEMA = P.Schema(
    name="test",
    types={"Document": frozenset({"document"}), "Sentence": frozenset({"sentence"}),
           "Fact": frozenset({"troponin_test", "chest_pain"}), "Quantity": frozenset({"troponin_value"}),
           "TimeRef": frozenset({"test_date", "onset_delay"}), "Entity": frozenset({"patient"}),
           "Uncertainty": frozenset({"untyped"}), "Discarded": frozenset({"boilerplate"})},
    rels={"result_of": frozenset({("troponin_test", "troponin_value")}),
          "at_time": frozenset({("troponin_test", "test_date")}),
          "about_subject": frozenset({("chest_pain", "patient"), ("troponin_test", "patient")}),
          "After": frozenset({("chest_pain", "onset_delay")})},
    functional=(frozenset({"result_of"}),),
)

S1 = (0, DOC.index(b". ") + 1)                      # not the "." inside "0.04"
S2 = (S1[1] + 1, sp(b"later.")[1])
S3 = (S2[1] + 1, len(DOC))


def base_nodes() -> list[P.Node]:
    return [
        P.Node("n0", "Document", "document", (), origin="structural"),
        P.Node("n1", "Sentence", "sentence", (S1,), origin="structural"),
        P.Node("n2", "Fact", "troponin_test", (sp(b"Troponin"),), score="0.91"),
        P.Node("n3", "Quantity", "troponin_value", (sp(b"0.04 ng/mL"),),
               value={"t": "quantity", "mag": "0.04", "unit": "ng_per_ml"}),
        P.Node("n4", "TimeRef", "test_date", (sp(b"2021-05-03"),), value={"t": "date", "y": 2021, "m": 5, "d": 3}),
        P.Node("n5", "Sentence", "sentence", (S2,), origin="structural"),
        P.Node("n6", "Fact", "chest_pain", (sp(b"Chest pain"),)),
        P.Node("n7", "TimeRef", "onset_delay", (sp(b"2 days"),), value={"t": "duration", "n": "2", "unit": "days"}),
        P.Node("n8", "Entity", "patient", (), origin="inferred"),
        P.Node("n9", "Discarded", "boilerplate", (S3,), origin="structural"),
        P.Node("n10", "Uncertainty", "untyped", (sp(b"began"),), polarity="Uncertain"),
    ]


def base_edges() -> list[P.Edge]:
    c = [("n0", "n1"), ("n1", "n2"), ("n1", "n3"), ("n1", "n4"), ("n0", "n5"), ("n5", "n6"), ("n5", "n7"),
         ("n0", "n8"), ("n0", "n9"), ("n5", "n10")]
    edges = [P.Edge(f"e{i}", "Contains", a, b, origin="structural") for i, (a, b) in enumerate(c)]
    n = len(edges)
    edges += [
        P.Edge(f"e{n}", "result_of", "n2", "n3", (sp(b"was"),)),
        P.Edge(f"e{n + 1}", "at_time", "n2", "n4", (sp(b"on"),)),
        P.Edge(f"e{n + 2}", "After", "n6", "n7", (sp(b"later"),)),
        P.Edge(f"e{n + 3}", "about_subject", "n6", "n8", origin="inferred"),
    ]
    return edges


def graph(nodes=None, edges=None, doc: bytes = DOC) -> P.Graph:
    return P.Graph.for_document(doc, base_nodes() if nodes is None else nodes, base_edges() if edges is None else edges)


def run(g: P.Graph, doc: bytes = DOC, schema: P.Schema = SCHEMA) -> V.Report:
    return V.verify(P.dumps(g), doc, schema)


def swap_node(nid: str, **kw) -> list[P.Node]:
    return [dataclasses.replace(n, **kw) if n.id == nid else n for n in base_nodes()]


def swap_edge(eid: str, **kw) -> list[P.Edge]:
    return [dataclasses.replace(e, **kw) if e.id == eid else e for e in base_edges()]


def edge_id(rel: str) -> str:
    return next(e.id for e in base_edges() if e.rel == rel)


# ---------------------------------------------------------------------------------------
# The valid graph
# ---------------------------------------------------------------------------------------

def test_the_fixture_passes_every_check():
    r = run(graph())
    assert r.ok, r.failures
    assert r.verified.digest == P.digest(P.dumps(graph()))
    # V9: bytes covered by no mention: the spaces and words between mentions.
    covered = set()
    for n in base_nodes():
        if n.kind in P.MENTION_KINDS:
            for s, e in n.spans:
                covered.update(range(s, e))
    assert r.unaccounted_bytes == len(DOC) - len(covered) > 0


def test_canonical_form_is_independent_of_build_order():
    shuffled = base_nodes()
    random.Random(1).shuffle(shuffled)
    edges = base_edges()[::-1]
    assert P.dumps(graph(shuffled, edges)) == P.dumps(graph())
    obj = json.loads(P.dumps(graph()))
    assert obj["nodes"][0]["kind"] == "Document"          # span-less nodes first
    assert [e["id"] for e in obj["edges"]] == [f"e{i}" for i in range(len(base_edges()))]   # numeric order
    assert "value" not in obj["nodes"][0] and "score" not in obj["nodes"][0]


def test_round_trip_is_exact():
    raw = P.dumps(graph())
    assert P.dumps(P.loads(raw)) == raw
    assert P.loads(raw) == dataclasses.replace(graph(), nodes=tuple(sorted(graph().nodes, key=P.Node.sort_key)))


def test_no_document_text_in_pg_json():
    raw = P.dumps(graph())
    for word in (b"Troponin", b"Chest", b"fax", b"ng/mL"):
        assert word not in raw


# ---------------------------------------------------------------------------------------
# One negative control per check. Each builds a graph that breaks exactly that check;
# where the break is clean, the test also requires that no other check fires, which
# shows the checks are independent.
# ---------------------------------------------------------------------------------------

def assert_only(r: V.Report, check: str):
    assert not r.ok and r.verified is None
    assert r.checks_failed() == {check}, r.failures


def test_v0_wrong_document():
    g = dataclasses.replace(graph(), doc_sha256="0" * 64)
    assert_only(run(g), "V0")
    g = dataclasses.replace(graph(), doc_len=len(DOC) + 1)
    assert_only(run(g), "V0")
    # the same graph against a different document of the same length
    other = DOC.replace(b"fax", b"fix")
    assert "V0" in run(graph(), doc=other).checks_failed()


def test_v1_spans_inside_d_and_on_character_boundaries():
    assert_only(run(graph(edges=swap_edge(edge_id("result_of"), cue_spans=((5, 5),)))), "V1")
    assert_only(run(graph(edges=swap_edge(edge_id("result_of"), cue_spans=((80, 999),)))), "V1")
    doc = "Fièvre was high.".encode()            # 'è' is two bytes: offsets 2 and 3
    nodes = [P.Node("n0", "Document", "document", (), origin="structural"),
             P.Node("n1", "Sentence", "sentence", ((0, len(doc)),), origin="structural"),
             P.Node("n2", "Discarded", "boilerplate", ((0, 3),))]                # ends inside 'è'
    edges = [P.Edge("e0", "Contains", "n0", "n1", origin="structural"),
             P.Edge("e1", "Contains", "n1", "n2", origin="structural")]
    assert_only(run(graph(nodes, edges, doc), doc=doc), "V1")
    nodes[2] = dataclasses.replace(nodes[2], spans=((0, 4),))                   # whole 'è': fine
    assert run(graph(nodes, edges, doc), doc=doc).ok


def test_v2_fragments_are_errors():
    i = DOC.index(b"Troponin")
    assert_only(run(graph(swap_node("n2", spans=((i + 1, i + 5),)))), "V2")       # "ropo"
    assert_only(run(graph(swap_node("n2", spans=((i, i + 5),)))), "V2")           # "Tropo"
    # an Uncertainty node is not a typed mention: a fragment is reported, not a V2 failure
    assert run(graph(swap_node("n10", spans=((i + 1, i + 5),)))).checks_failed() == {"V4"}


@pytest.mark.parametrize("left,right,whole", [(b"", b"", True), (b" ", b".", True), (b"x", b"", False),
                                              (b"", b"9", False), (b"(", b")", True), ("é".encode(), b"", False)])
def test_word_boundary_table(left, right, whole):
    doc = left + b"pain" + right
    assert V.on_word_boundaries(doc, len(left), len(left) + 4) is whole


def test_v3_ids_and_endpoints():
    nodes = base_nodes() + [P.Node("n2", "Fact", "chest_pain", (sp(b"Chest pain"),))]
    assert "V3" in run(graph(nodes)).checks_failed()
    assert_only(run(graph(edges=swap_edge(edge_id("at_time"), dst="n99"))), "V3")
    assert "V3" in run(graph(swap_node("n10", id="n010"))).checks_failed()
    assert "V3" in run(graph(swap_node("n10", id="x10"))).checks_failed()
    dup = base_edges() + [dataclasses.replace(base_edges()[-1])]
    assert "V3" in run(graph(edges=dup)).checks_failed()


def test_v4_one_contains_tree():
    edges = [e for e in base_edges() if not (e.rel == "Contains" and e.dst == "n10")]
    assert_only(run(graph(edges=edges)), "V4")                                      # an orphan
    edges = base_edges() + [P.Edge("e99", "Contains", "n1", "n6", origin="structural")]
    assert_only(run(graph(edges=edges)), "V4")                                      # two parents
    edges = swap_edge("e1", src="n5")                                               # "Troponin" under sentence 2
    assert_only(run(graph(edges=edges)), "V4")
    assert_only(run(graph(edges=swap_edge("e1", origin="inferred"))), "V4")         # Contains is structural
    nodes = base_nodes() + [P.Node("n11", "Document", "document", (), origin="structural")]
    assert "V4" in run(graph(nodes)).checks_failed()                                # two Documents
    assert_only(run(graph(swap_node("n0", spans=((0, 1),)))), "V4")                 # Document with a span
    assert_only(run(graph(swap_node("n6", spans=()))), "V4")                        # span-less Fact
    # a cycle of sentences that never reaches the Document
    edges = [e for e in base_edges() if e.id != "e4"] + [P.Edge("e99", "Contains", "n5", "n1", origin="structural"),
                                                        P.Edge("e98", "Contains", "n1", "n5", origin="structural")]
    edges = [e for e in edges if e.id != "e0"]
    assert "V4" in run(graph(edges=edges)).checks_failed()
    edges = swap_edge("e0", dst="n2")                                               # Document -> Fact directly
    assert "V4" in run(graph(edges=edges)).checks_failed()


# ---------------------------------------------------------------------------------------
# Sections (PG-1.1): Document -> Section -> Sentence -> mention, over a document laid out
# as ADJ110 5.3 lays out a report: each field under a header line, an empty field kept
# as its header only (and given no Section node).
# ---------------------------------------------------------------------------------------

DOC_S = (b"SYMPTOM_TEXT:\nChest pain began.\n\nLAB_DATA:\nTroponin was 0.04 ng/mL.\n\nHISTORY:\n\n\n"
         b"CUR_ILL:\nNone reported.\n")
SECTION_TYPES = frozenset({"symptom_text", "lab_data", "history", "cur_ill"})
SCHEMA_S = P.Schema(name="tests", types={**SCHEMA.types, "Section": SECTION_TYPES}, rels=SCHEMA.rels,
                    functional=SCHEMA.functional)


def _field(text: bytes) -> tuple[int, int]:
    return sp(text, DOC_S)


F1, F2, F3 = _field(b"Chest pain began."), _field(b"Troponin was 0.04 ng/mL."), _field(b"None reported.")


def s_nodes() -> list[P.Node]:
    return [
        P.Node("n0", "Document", "document", (), origin="structural"),
        P.Node("n1", "Section", "symptom_text", (F1,), origin="structural"),
        P.Node("n2", "Sentence", "sentence", (F1,), origin="structural"),
        P.Node("n3", "Fact", "chest_pain", (sp(b"Chest pain", DOC_S),)),
        P.Node("n4", "Section", "lab_data", (F2,), origin="structural"),
        P.Node("n5", "Sentence", "sentence", (F2,), origin="structural"),
        P.Node("n6", "Fact", "troponin_test", (sp(b"Troponin", DOC_S),)),
        P.Node("n7", "Quantity", "troponin_value", (sp(b"0.04 ng/mL", DOC_S),),
               value={"t": "quantity", "mag": "0.04", "unit": "ng_per_ml"}),
        P.Node("n8", "Section", "cur_ill", (F3,), origin="structural"),
        P.Node("n9", "Sentence", "sentence", (F3,), origin="structural"),
        P.Node("n10", "Uncertainty", "untyped", (sp(b"None", DOC_S),), polarity="Uncertain"),
    ]


S_CONTAINS = [("n0", "n1"), ("n1", "n2"), ("n2", "n3"), ("n0", "n4"), ("n4", "n5"), ("n5", "n6"), ("n5", "n7"),
              ("n0", "n8"), ("n8", "n9"), ("n9", "n10")]


def s_edges() -> list[P.Edge]:
    edges = [P.Edge(f"e{i}", "Contains", a, b, origin="structural") for i, (a, b) in enumerate(S_CONTAINS)]
    return edges + [P.Edge("e10", "result_of", "n6", "n7", (sp(b"was", DOC_S),))]


def s_run(nodes=None, edges=None, schema: P.Schema = SCHEMA_S) -> V.Report:
    g = P.Graph.for_document(DOC_S, s_nodes() if nodes is None else nodes, s_edges() if edges is None else edges)
    return V.verify(P.dumps(g), DOC_S, schema)


def s_swap_node(nid: str, **kw) -> list[P.Node]:
    return [dataclasses.replace(n, **kw) if n.id == nid else n for n in s_nodes()]


def s_swap_edge(eid: str, **kw) -> list[P.Edge]:
    return [dataclasses.replace(e, **kw) if e.id == eid else e for e in s_edges()]


def test_a_sectioned_graph_passes_and_its_headers_are_unaccounted():
    r = s_run()
    assert r.ok, r.failures
    # V9: a Section is structural, not a mention, so its bytes are not "accounted for":
    # the header lines and separators stay in the measure, with the gaps between mentions.
    mention = set()
    for n in s_nodes():
        if n.kind in P.MENTION_KINDS:
            for s, e in n.spans:
                mention.update(range(s, e))
    assert r.unaccounted_bytes == len(DOC_S) - len(mention)
    headers = len(b"SYMPTOM_TEXT:\n") + len(b"\n\nLAB_DATA:\n") + len(b"\n\nHISTORY:\n\n\nCUR_ILL:\n") + 1
    assert r.unaccounted_bytes > headers


def test_a_section_lowers_as_a_node_and_its_contains_edges():
    lines = L.lower(s_run().verified, "c0")
    assert "relate node(c0, n4, lab_data, affirmed, present, structural)" in lines
    assert "relate edge(c0, e3, contains, n0, n4, structural)" in lines      # Document -> Section
    assert "relate edge(c0, e4, contains, n4, n5, structural)" in lines      # Section -> Sentence
    # canonical order is by (start, end, id) as for every node: "Chest pain" ends before
    # its field, and a Section comes before a Sentence over the same bytes by id number
    obj = json.loads(P.dumps(P.Graph.for_document(DOC_S, s_nodes(), s_edges())))
    assert [n["id"] for n in obj["nodes"][:4]] == ["n0", "n3", "n1", "n2"]


def test_sections_are_structural_spans_not_mentions():
    assert "Section" in P.KINDS and "Section" not in P.MENTION_KINDS | P.WORD_KINDS | P.VALUE_KINDS
    # a field cut at its byte cap may end inside a word: not a V2 failure for a Section
    cut = s_swap_node("n8", spans=((F3[0], F3[1] - 3),))           # "None report"
    nodes = [dataclasses.replace(n, spans=((F3[0], F3[1] - 3),)) if n.id == "n9" else n for n in cut]
    assert s_run(nodes).ok
    assert s_run(edges=[e for e in s_edges() if e.dst != "n9" and e.src != "n9"],
                 nodes=[n for n in s_nodes() if n.id not in ("n9", "n10")]).ok   # an empty Section is fine
    assert_only(s_run(s_swap_node("n4", spans=())), "V4")                      # a Section has a span
    assert_only(s_run(s_swap_node("n4", value={"t": "date", "y": 2021, "m": 5, "d": 3})), "V7")


def test_v4_a_section_outside_its_document():
    assert_only(s_run(edges=[e for e in s_edges() if e.id != "e3"]), "V4")           # not in the tree
    assert_only(s_run(edges=s_swap_edge("e3", src="n2")), "V4")                      # under a Sentence
    assert_only(s_run(edges=s_swap_edge("e3", src="n3")), "V4")                      # under a mention
    assert_only(s_run(s_swap_node("n8", spans=((F3[0], len(DOC_S) + 5),))), "V1")    # past the end of D


def test_v4_a_sentence_crossing_two_sections():
    across = (F1[0], F2[1])
    assert_only(s_run(s_swap_node("n2", spans=(across,))), "V4")
    assert_only(s_run(s_swap_node("n5", spans=((F1[0], F2[1]),))), "V4")


def test_v4_sections_throughout_or_not_at_all():
    assert_only(s_run(edges=s_swap_edge("e4", src="n0")), "V4")       # one Sentence straight off the Document
    # the other way round: the flat PG-1 fixture with a Section around its first sentence only
    nodes = base_nodes() + [P.Node("n11", "Section", "symptom_text", (S1,), origin="structural")]
    edges = swap_edge("e0", dst="n11") + [P.Edge("e99", "Contains", "n11", "n1", origin="structural")]
    r = run(graph(nodes, edges), schema=SCHEMA_S)
    assert r.checks_failed() == {"V4"} and any("outside every Section" in f.message for f in r.failures)
    # its second sentence in a Section too: valid again
    nodes += [P.Node("n12", "Section", "lab_data", (S2,), origin="structural")]
    edges = [e for e in edges if e.id != "e4"] + [P.Edge("e98", "Contains", "n0", "n12", origin="structural"),
                                                 P.Edge("e97", "Contains", "n12", "n5", origin="structural")]
    assert run(graph(nodes, edges), schema=SCHEMA_S).ok
    assert run(graph(), schema=SCHEMA_S).ok                            # and no Section at all is fine


def test_v4_sections_do_not_overlap():
    assert_only(s_run(s_swap_node("n1", spans=((F1[0], F2[1]),))), "V4")   # n1 swallows n4
    assert_only(s_run(s_swap_node("n4", spans=((F1[0], F2[1]),))), "V4")   # n4 starts inside n1
    # two Sections over the same bytes
    nodes = s_nodes() + [P.Node("n11", "Section", "history", (F3,), origin="structural")]
    edges = s_edges() + [P.Edge("e11", "Contains", "n0", "n11", origin="structural")]
    assert_only(s_run(nodes, edges), "V4")
    # touching is not overlapping: [a, b) and [b, c)
    touching = s_swap_node("n1", spans=((F1[0], F2[0]),))
    assert s_run(touching).ok


def test_v4_a_section_under_a_section():
    assert "V4" in s_run(edges=s_swap_edge("e3", src="n1")).checks_failed()
    # nested cleanly inside its parent: still V4 (a Section cannot contain a Section)
    nodes = s_nodes() + [P.Node("n11", "Section", "history", (F2,), origin="structural")]
    edges = s_swap_edge("e4", src="n11") + [P.Edge("e11", "Contains", "n4", "n11", origin="structural")]
    r = s_run(nodes, edges)
    assert r.checks_failed() == {"V4"}
    assert any("a Section cannot contain a Section" in f.message for f in r.failures)
    assert_only(s_run(edges=s_swap_edge("e5", src="n4")), "V4")               # a Section cannot hold a Fact


def test_v5_a_section_type_outside_the_schema():
    assert_only(s_run(s_swap_node("n4", type="labs")), "V5")
    assert_only(s_run(s_swap_node("n4", type="sentence")), "V5")              # another kind's word
    assert s_run(schema=SCHEMA).checks_failed() == {"V5"}                       # a schema with no Sections


@pytest.mark.parametrize("sections,found", [
    ([], []),
    ([("n1", [(0, 10)]), ("n2", [(10, 20)])], []),                          # touching
    ([("n1", [(0, 10)]), ("n2", [(5, 20)])], [(0, 1, 5, 20)]),
    ([("n1", [(0, 30)]), ("n2", [(5, 10)]), ("n3", [(12, 14)])], [(0, 1, 5, 10), (0, 2, 12, 14)]),
    ([("n1", [(0, 10), (5, 20)])], []),                                     # one Section's own spans
    ([("n1", [(0, 10), (5, 20)]), ("n2", [(15, 16)])], [(0, 1, 15, 16)]),
    ([("n1", [(0, 10)]), ("n1", [(0, 10)])], [(0, 1, 0, 10)]),              # a duplicated id is two nodes
    ([("n1", [(3, 3)]), ("n2", [(2, 4)])], []),                             # an empty span (V1) is skipped
])
def test_overlapping_sections_sweep(sections, found):
    """Each item is (earlier node, later node, the later node's span), by node index."""
    nodes = [P.Node(i, "Section", "lab_data", tuple(spans)) for i, spans in sections]
    nodes.append(P.Node("n9", "Sentence", "sentence", ((0, 99),)))         # other kinds are ignored
    assert V.overlapping_sections(nodes) == found


def test_many_overlapping_sections_cost_one_sort_and_capped_messages():
    import time

    doc = b"x " * 50000
    n = 20000
    nodes = [P.Node("n0", "Document", "document", (), origin="structural")]
    nodes += [P.Node(f"n{i}", "Section", "lab_data", ((0, len(doc)),), origin="structural") for i in range(1, n)]
    edges = [P.Edge(f"e{i}", "Contains", "n0", f"n{i}", origin="structural") for i in range(1, n)]
    raw = P.dumps(graph(nodes, edges, doc))
    t = time.perf_counter()
    r = V.verify(raw, doc, SCHEMA_S, limits=P.Limits(max_bytes=len(raw)))
    assert time.perf_counter() - t < 10
    assert r.checks_failed() == {"V4"}
    v4 = [f for f in r.failures if f.check == "V4"]
    assert len(v4) == V.MAX_MESSAGES_PER_CHECK + 1 and v4[-1].message.startswith(f"... and {n - 2 - 64} more V4")


def test_v5_vocabulary_and_schema():
    assert_only(run(graph(swap_node("n6", type="myocarditis"))), "V5")             # type not in the vocabulary
    assert "V5" in run(graph(swap_node("n6", kind="Entity"))).checks_failed()     # a Fact type on an Entity
    assert_only(run(graph(swap_node("n6", polarity="Inherit"))), "V5")
    assert_only(run(graph(edges=swap_edge(edge_id("at_time"), rel="during_stay"))), "V5")     # unknown relation
    assert_only(run(graph(edges=swap_edge(edge_id("at_time"), dst="n7"))), "V5")    # wrong endpoint types
    two = base_edges() + [P.Edge("e99", "result_of", "n2", "n3", (sp(b"was"),))]
    assert_only(run(graph(edges=two)), "V5")                                        # single-valued group


def test_v6_edge_origin_against_cue_spans():
    assert_only(run(graph(edges=swap_edge(edge_id("result_of"), cue_spans=()))), "V6")
    assert_only(run(graph(edges=swap_edge(edge_id("about_subject"), cue_spans=(sp(b"by"),)))), "V6")
    # structural edges may cite bytes or not
    assert run(graph(edges=swap_edge(edge_id("result_of"), origin="structural", cue_spans=()))).ok


def test_v7_values_are_re_read():
    assert_only(run(graph(swap_node("n3", value={"t": "quantity", "mag": "0.4", "unit": "ng_per_ml"}))), "V7")
    assert_only(run(graph(swap_node("n3", value={"t": "quantity", "mag": "0.04", "unit": "ng_per_l"}))), "V7")
    assert_only(run(graph(swap_node("n4", value={"t": "date", "y": 2021, "m": 3, "d": 5}))), "V7")
    assert_only(run(graph(swap_node("n7", value=None))), "V7")                      # value missing
    assert_only(run(graph(swap_node("n6", value={"t": "duration", "n": "2", "unit": "days"}))), "V7")


def test_v7_reader_is_injected():
    always_none = lambda kind, b: None  # noqa: E731
    r = V.verify(P.dumps(graph()), DOC, SCHEMA, read_value=always_none)
    assert r.checks_failed() == {"V7"}


def test_v8_limits_before_parsing():
    raw = P.dumps(graph())
    small = P.Limits(max_bytes=len(raw) - 1)
    r = V.verify(raw, DOC, SCHEMA, limits=small)
    assert_only(r, "V8")
    deep = b"[" * 100000 + b"]" * 100000
    assert_only(V.verify(deep, DOC, SCHEMA), "V8")
    assert_only(V.verify(raw, DOC, SCHEMA, limits=P.Limits(n_max=3)), "V8")
    assert_only(V.verify(raw, DOC, SCHEMA, limits=P.Limits(max_doc=10)), "V8")


def valued(o: dict, t: str) -> dict:
    """The value object of the first node whose value has type ``t``."""
    return next(n["value"] for n in o["nodes"] if n.get("value", {}).get("t") == t)


@pytest.mark.parametrize("mutate", [
    lambda o: o.update(pg=2),
    lambda o: o.update(extra=1),
    lambda o: o.pop("edges"),
    lambda o: o.update(doc_sha256="ABC"),
    lambda o: o.update(doc_len=-1),
    lambda o: o.update(doc_len=True),
    lambda o: o["nodes"][2].update(type="x" * 200),
    lambda o: o["nodes"][2].update(spans=[[1, 2]] * 17),
    lambda o: o["nodes"][2].update(spans=[[1, 2, 3]]),
    lambda o: o["nodes"][2].update(spans=[["1", 2]]),
    lambda o: o["nodes"][2].update(score="0.5000000"),
    lambda o: o["nodes"][2].update(score="0.910"),          # one score, one spelling: no trailing zeros
    lambda o: o["nodes"][2].update(score="1.0"),
    lambda o: o["nodes"][2].update(colour="red"),
    lambda o: o["nodes"][2].pop("origin"),
    lambda o: valued(o, "quantity").update(mag="4e-2"),
    lambda o: valued(o, "quantity").update(t="ratio"),
    lambda o: valued(o, "date").update(y="2021"),
    lambda o: o["edges"][0].update(to=7),
])
def test_v8_malformed_fields(mutate):
    o = json.loads(P.dumps(graph()))
    mutate(o)
    raw = json.dumps(o, sort_keys=True, separators=(",", ":")).encode()
    assert_only(V.verify(raw, DOC, SCHEMA), "V8")


@pytest.mark.parametrize("raw", [b"", b"not json", b'{"pg":1,"pg":1}', b'{"pg":1.0}', b'{"pg":NaN}', b"\xff\xfe",
                                 b"[]", b'"pg"', "{}".encode("utf-16")])
def test_v8_not_pg_json(raw):
    assert_only(V.verify(raw, DOC, SCHEMA), "V8")


def test_nesting_depth_ignores_brackets_in_strings():
    assert P.nesting_depth(b'{"a":1}', 9) == 1
    assert P.nesting_depth(b'{"a":[[1]]}', 9) == 3
    assert P.nesting_depth(b'{"a":"[[[["}', 9) == 1
    assert P.nesting_depth(b'{"a":"\\"[[[["}', 9) == 1                 # escaped quote stays in the string
    assert P.nesting_depth(b"[" * 50, 5) == 6                          # stops at cap + 1
    assert P.nesting_depth(P.dumps(graph()), 9) == 5                   # what a real PG needs


def test_v9_is_reported_not_gated():
    nodes = [n for n in base_nodes() if n.id != "n9"]
    edges = [e for e in base_edges() if e.dst != "n9"]
    r = run(graph(nodes, edges))
    assert r.ok
    assert r.unaccounted_bytes == run(graph()).unaccounted_bytes + (S3[1] - S3[0])


def test_v10_input_must_be_canonical():
    o = json.loads(P.dumps(graph()))
    assert_only(V.verify(json.dumps(o, sort_keys=True).encode(), DOC, SCHEMA), "V10")     # whitespace
    o["nodes"] = o["nodes"][::-1]
    assert_only(V.verify(json.dumps(o, sort_keys=True, separators=(",", ":")).encode(), DOC, SCHEMA), "V10")


def test_every_failure_is_reported_at_once():
    nodes = swap_node("n6", type="myocarditis")
    edges = swap_edge(edge_id("result_of"), cue_spans=())
    g = dataclasses.replace(graph(nodes, edges), doc_len=len(DOC) + 1)
    assert run(g).checks_failed() == {"V0", "V5", "V6"}


# ---------------------------------------------------------------------------------------
# Schema construction
# ---------------------------------------------------------------------------------------

@pytest.mark.parametrize("kw", [
    {"types": {"Fact": frozenset({"a"}), "Entity": frozenset({"a"})}, "rels": {}},          # type in two kinds
    {"types": {"Widget": frozenset({"a"})}, "rels": {}},                                      # unknown kind
    {"types": {"Fact": frozenset({"Bad"})}, "rels": {}},                                      # not a word
    {"types": {}, "rels": {"Contains": frozenset()}},                                         # Contains is V4's
    {"types": {}, "rels": {"same_as": frozenset()}},                                          # collides with SameAs
    {"types": {}, "rels": {"Has-Dash": frozenset()}},
    {"types": {}, "rels": {}, "functional": (frozenset({"nope"}),)},
    # functional groups: empty, repeated, overlapping (PG-3 security review)
    {"types": {}, "rels": {"r": frozenset()}, "functional": (frozenset(),)},
    {"types": {}, "rels": {"r": frozenset()}, "functional": (frozenset({"r"}), frozenset({"r"}))},
    {"types": {}, "rels": {"r": frozenset(), "s": frozenset()}, "functional": (frozenset({"r", "s"}), frozenset({"s"}))},
])
def test_schema_rejects_bad_vocabularies(kw):
    with pytest.raises(ValueError):
        P.Schema(name="bad", **kw)


def _sized_schema(words: int = 1, rels: int = 1, pairs: int = 1, groups: int = 0) -> P.Schema:
    return P.Schema(name="t", types={"Fact": frozenset(f"w{i}" for i in range(words))},
                    rels={f"r{i}": frozenset((f"a{j}", f"b{i}") for j in range(pairs)) for i in range(rels)},
                    functional=tuple(frozenset({f"r{i}"}) for i in range(groups)))


@pytest.mark.parametrize("field,cap", [("words", P.SCHEMA_MAX_TYPE_WORDS), ("rels", P.SCHEMA_MAX_RELATIONS),
                                       ("pairs", P.SCHEMA_MAX_RELATION_PAIRS // 64),
                                       ("groups", P.SCHEMA_MAX_FUNCTIONAL_GROUPS)])
def test_schema_sizes_are_capped(field, cap):
    """Each cap admits its limit and refuses one more (the same caps as the Rust crate)."""
    def make(n):
        kw = {field: n}
        if field == "pairs":
            kw["rels"] = 64
        if field == "groups":
            kw["rels"] = n
        return _sized_schema(**kw)
    make(cap)
    with pytest.raises(ValueError, match="at most"):
        make(cap + 1)


def test_schema_group_of_maps_each_functional_relation_to_its_group():
    s = P.Schema(name="t", types={}, rels={"r": frozenset(), "Before": frozenset(), "After": frozenset()},
                 functional=(frozenset({"r"}), frozenset({"Before", "After"})))
    assert s.group_of == {"r": 0, "Before": 1, "After": 1}
    assert s == P.Schema.from_json(s.to_json())                  # derived, so not compared


def test_functional_failures_come_by_group_then_node():
    s = P.Schema(name="t", types=dict(SCHEMA.types), rels=dict(SCHEMA.rels),
                 functional=(frozenset({"result_of"}), frozenset({"at_time", "about_subject"})))
    n = len(base_edges())
    extra = [P.Edge(f"e{n}", "result_of", "n2", "n3", (sp(b"was"),)),
             P.Edge(f"e{n + 1}", "about_subject", "n2", "n8", origin="inferred")]
    r = run(graph(edges=base_edges() + extra), schema=s)
    assert [f.message for f in r.failures if f.check == "V5"] == [
        "node n2: 2 edges from single-valued group 0 (result_of, ...)",
        "node n2: 2 edges from single-valued group 1 (about_subject, ...)",
    ]


def test_failure_messages_are_capped_per_check():
    """200 V1 failures keep 64 messages and one summary, the same text as Rust's; the code
    set and the V9 measure stay exact."""
    far = len(DOC) + 10
    def with_bad(k):
        nodes = base_nodes() + [P.Node(f"n{1000 + i}", "Discarded", "boilerplate", ((far, far + 1),), origin="structural")
                                for i in range(k)]
        edges = base_edges() + [P.Edge(f"e{1000 + i}", "Contains", "n0", f"n{1000 + i}", origin="structural")
                                for i in range(k)]
        return run(graph(nodes, edges))
    r = with_bad(200)
    assert r.checks_failed() == {"V1"}
    assert len(r.failures) == V.MAX_MESSAGES_PER_CHECK + 1
    assert r.failures[-1].message == "... and 136 more V1 failures (64 messages are kept per check)"
    assert r.unaccounted_bytes == run(graph()).unaccounted_bytes
    assert len(with_bad(64).failures) == 64                        # at the cap: no summary


def test_schema_kind_of():
    assert SCHEMA.kind_of("troponin_value") == "Quantity"
    assert SCHEMA.kind_of("nothing") is None


# ---------------------------------------------------------------------------------------
# The value reader
# ---------------------------------------------------------------------------------------

@pytest.mark.parametrize("kind,text,value", [
    ("Quantity", "0.04 ng/mL", {"t": "quantity", "mag": "0.04", "unit": "ng_per_ml"}),
    ("Quantity", "0.040ng/ml", {"t": "quantity", "mag": "0.040", "unit": "ng_per_ml"}),
    ("Quantity", "12 ng/L", {"t": "quantity", "mag": "12", "unit": "ng_per_l"}),
    ("Quantity", "45%", {"t": "quantity", "mag": "45", "unit": "percent"}),
    ("Quantity", "0.04 furlongs", None),
    ("Quantity", ".04 ng/mL", None),
    ("Quantity", "007 ng/mL", None),
    ("Quantity", "0.04  ng/mL", None),
    ("TimeRef", "2021-05-03", {"t": "date", "y": 2021, "m": 5, "d": 3}),
    ("TimeRef", "5/3/2021", {"t": "date", "y": 2021, "m": 5, "d": 3}),
    ("TimeRef", "2/30/2021", None),
    ("TimeRef", "2021-13-01", None),
    ("TimeRef", "2 days", {"t": "duration", "n": "2", "unit": "days"}),
    ("TimeRef", "3 hrs", {"t": "duration", "n": "3", "unit": "hours"}),
    ("TimeRef", "2 fortnights", None),
    ("Fact", "2 days", None),
])
def test_value_reader(kind, text, value):
    assert VAL.read_value(kind, text.encode()) == value


def test_value_reader_rejects_bad_utf8_and_takes_a_unit_table():
    assert VAL.read_value("Quantity", b"\xff ng/mL") is None
    assert VAL.read_quantity("3 widgets", {"widgets": "widget"}) == {"t": "quantity", "mag": "3", "unit": "widget"}


# ---------------------------------------------------------------------------------------
# Lowering
# ---------------------------------------------------------------------------------------

def test_lowering_writes_whitelisted_tokens_only():
    v = run(graph()).verified
    lines = L.lower(v, "c7")
    assert "relate node(c7, n2, troponin_test, affirmed, present, extracted)" in lines
    assert "relate value(c7, n3, quantity(0.04, ng_per_ml))" in lines
    assert "relate value(c7, n4, date(2021, 5, 3))" in lines
    assert "relate value(c7, n7, duration(2, days))" in lines
    assert "relate node(c7, n10, untyped, uncertain, present, extracted)" in lines
    assert any(x.startswith("relate edge(c7, e") and ", after, n6, n7, extracted)" in x for x in lines)
    assert any(", contains, n0, n1, structural)" in x for x in lines)
    for x in lines:
        assert all(ch.isalnum() or ch in " ,()._" for ch in x), x


def test_lowering_refuses_unverified_graphs_and_bad_atoms():
    with pytest.raises(TypeError):
        L.lower(graph(), "c0")
    v = run(graph()).verified
    for bad in ("C0", "c0) relate x(", "", "0c"):
        with pytest.raises(ValueError):
            L.lower(v, bad)


@pytest.mark.parametrize("change,slot", [
    ({"node": {"type": "x), evil(y"}}, "node type"),
    ({"node": {"polarity": "Affirmed), evil(y"}}, "polarity"),
    ({"node": {"polarity": "Inherit"}}, "polarity"),
    ({"node": {"modality": "present"}}, "modality"),
    ({"node": {"origin": "guessed"}}, "origin"),
    ({"node": {"id": "n2), evil(y"}}, "node id"),
    ({"node": {"value": {"t": "quantity", "mag": "1), evil(y", "unit": "ng_per_ml"}}}, "magnitude"),
    ({"node": {"value": {"t": "duration", "n": "1e5", "unit": "days"}}}, "magnitude"),
    ({"edge": {"rel": "r), evil(y"}}, "relation"),
    ({"edge": {"dst": "n3), evil(y"}}, "edge endpoint"),
    ({"edge": {"id": "e1x"}}, "edge id"),
    ({"edge": {"id": "e011"}}, "edge id"),
    ({"node": {"id": "n03"}}, "node id"),
])
def test_lowering_checks_every_token_without_trusting_the_verifier(change, slot):
    """Defence in depth (PG-3 security review): a ``Verified`` made without ``verify``
    (Python cannot stop that; Rust's control build can, by skipping V5) still cannot get a
    token past its slot's whitelist into program text."""
    g = graph()
    nodes = [dataclasses.replace(n, **change["node"]) if n.id == "n3" else n for n in g.nodes] \
        if "node" in change else list(g.nodes)
    edges = [dataclasses.replace(e, **change["edge"]) if e.rel == "result_of" else e for e in g.edges] \
        if "edge" in change else list(g.edges)
    forged = V.Verified(dataclasses.replace(g, nodes=tuple(nodes), edges=tuple(edges)), "0" * 64, 0, "test")
    with pytest.raises(ValueError, match=f"^{slot} "):
        L.lower(forged, "c0")


def test_ir_names_lower_to_snake_case():
    assert L.lower_rel("SameAs") == "same_as" and L.lower_rel("result_of") == "result_of"
    assert P._snake("FamilyHistory") == "family_history" and L.lower_polarity("Denied") == "denied"


def test_cite_turns_ids_back_into_spans():
    v = run(graph()).verified
    rid = edge_id("result_of")
    assert L.cite(v, ["n3", rid]) == {"n3": [list(sp(b"0.04 ng/mL"))], rid: [list(sp(b"was"))]}


# ---------------------------------------------------------------------------------------
# ADJ109's flat facts as graphs, and the fact/7 view
# ---------------------------------------------------------------------------------------

FLAT_DOC = b"Her mother died in 2010. Patient was admitted to the ER. No hospitalization required."


def fsp(word: bytes) -> list[int]:
    return list(sp(word, FLAT_DOC))


def sentence_of(span):
    s = FLAT_DOC.rfind(b". ", 0, span[0])
    s = 0 if s < 0 else s + 2
    return (s, FLAT_DOC.index(b".", span[1]) + 1)


FLAT = [
    {"kind": "death", "polarity": "affirmed", "subject": "other", "timing": "before_vaccination", "setting": "none",
     "span": fsp(b"died")},
    {"kind": "hospitalised", "polarity": "affirmed", "subject": "patient", "timing": "unknown", "setting": "er",
     "span": fsp(b"admitted")},
    {"kind": "hospitalised", "polarity": "negated", "subject": "patient", "timing": "unknown", "setting": "none",
     "span": fsp(b"hospitalization")},
]


def flat_graph(facts=FLAT, cue_of=None) -> V.Report:
    g = A.from_flat(FLAT_DOC, facts, sentence_of, cue_of)
    return V.verify(P.dumps(g), FLAT_DOC, A.SCHEMA)


def strip(facts):
    return [{k: f[k] for k in ("kind", "polarity", "subject", "timing", "setting", "span")} for f in facts]


def test_flat_facts_round_trip_through_the_graph():
    r = flat_graph()
    assert r.ok, r.failures
    assert strip(A.view(r.verified)) == FLAT


def test_a_default_attribute_has_no_edge():
    only = [dict(FLAT[2])]                     # patient, unknown timing, no setting
    r = flat_graph(only)
    assert r.ok
    rels = {e.rel for e in r.verified.graph.edges}
    assert rels == {"Contains"}                # the flattest graph: Document -> Sentence -> Fact
    assert len(r.verified.graph.nodes) == 3


def test_cues_make_extracted_edges_and_no_cues_make_inferred_ones():
    cue = {"subject": [tuple(fsp(b"mother"))], "setting": [tuple(fsp(b"ER"))]}
    r = flat_graph(cue_of=lambda f, field: cue.get(field, []))
    assert r.ok, r.failures
    origin = {e.rel: e.origin for e in r.verified.graph.edges if e.rel != "Contains"}
    assert origin == {"about_subject": "extracted", "Before": "inferred", "in_setting": "extracted"}


def test_every_adj109_fact_round_trips():
    """All 9 x 3^4 = 729 ADJ109 facts (rulebook/equivalence.py's domain) survive
    flat -> graph -> verify -> view unchanged."""
    doc = b"alpha beta"
    domain = itertools.product(A.KINDS, ("affirmed", "negated", "uncertain"), ("patient", "other", "unknown"),
                               ("after_vaccination", "before_vaccination", "unknown"), ("none", "er", "observation"))
    for k, p, s, t, z in domain:
        f = {"kind": k, "polarity": p, "subject": s, "timing": t, "setting": z, "span": [0, 5]}
        g = A.from_flat(doc, [f], lambda span: (0, len(doc)))
        r = V.verify(P.dumps(g), doc, A.SCHEMA)
        assert r.ok, (f, r.failures)
        assert strip(A.view(r.verified)) == [f]


def test_view_refuses_other_schemas_and_multi_span_mentions():
    with pytest.raises(TypeError):
        A.view(run(graph()).verified)
    r = flat_graph()
    g = r.verified.graph
    nodes = [dataclasses.replace(n, spans=(n.spans[0], n.spans[0])) if n.kind == "Fact" else n for n in g.nodes]
    bad = dataclasses.replace(r.verified, graph=dataclasses.replace(g, nodes=tuple(nodes)))
    with pytest.raises(ValueError):
        A.view(bad)


def test_conflicting_attributes_fail_v5():
    r = flat_graph()
    g = r.verified.graph
    death = next(n.id for n in g.nodes if n.type == "death")
    vacc = next(n.id for n in g.nodes if n.type == "vaccination")
    edges = g.edges + (P.Edge("e99", "After", death, vacc, origin="inferred"),)
    r2 = V.verify(P.dumps(dataclasses.replace(g, edges=edges)), FLAT_DOC, A.SCHEMA)
    assert r2.checks_failed() == {"V5"}


def test_view_rules_name_every_kind_and_mapping():
    text = A.view_rules()
    for k in A.KINDS:
        assert f"relate view_kind({k})" in text
    for a, b in (("denied", "negated"), ("other_person", "other"), ("before", "before_vaccination"),
                 ("er_setting", "er")):
        assert f"({a}, {b})" in text


ADJRUN = os.environ.get("ADJRUN")


@pytest.mark.skipif(not ADJRUN, reason="set ADJRUN to a built adjrun binary to run the Adj-Lang view")
def test_adj_lang_view_matches_the_python_view_and_rulebook():
    import seriousness as R

    rulebook = open(os.path.join(ADJ109, "rulebook", "seriousness.adj"), encoding="utf-8").read()
    r = flat_graph()
    prog = "\n".join([rulebook, A.view_rules(), *L.lower(r.verified, "c0"),
                      "? fact($C, $F, $K, $P, $S, $T, $Z)", "? met($C, $K, $F)", "? rejected($C, $F, $G)",
                      "? serious($C)", "? insufficient($C)", "? not_serious($C)"])
    p = subprocess.run([ADJRUN], input=prog, capture_output=True, text=True, check=True)
    out = set(p.stdout.split("\n")) - {""}
    py = {f"fact(c0, {f['id']}, {f['kind']}, {f['polarity']}, {f['subject']}, {f['timing']}, {f['setting']})"
          for f in A.view(r.verified)}
    assert py <= out
    d = R.decide(FLAT, frozenset())
    ids = {tuple(f["span"]): f["id"] for f in A.view(r.verified)}
    assert {f"rejected(c0, {ids[tuple(s)]}, {g})" for _, s, g in d["rejected"]} <= out
    assert f"{d['output']}(c0)" in out


# ---------------------------------------------------------------------------------------
# Cost on hostile graphs: the checks stay near-linear
# ---------------------------------------------------------------------------------------

@pytest.mark.parametrize("spans,covered", [([], 0), ([(0, 4), (2, 6), (8, 9)], 7), ([(0, 9), (1, 2), (3, 4)], 9),
                                           ([(5, 6), (0, 1), (5, 6)], 2), ([(0, 3), (3, 6)], 6)])
def test_covered_bytes_is_the_union(spans, covered):
    assert V.covered_bytes(spans) == covered


def test_reaches_document_handles_cycles_and_orphans():
    nodes = {"n0": P.Node("n0", "Document", "document", ()), "n1": P.Node("n1", "Sentence", "sentence", ((0, 1),)),
             "n2": P.Node("n2", "Sentence", "sentence", ((0, 1),)), "n3": P.Node("n3", "Sentence", "sentence", ((0, 1),))}
    parent = {"n1": "n0", "n2": "n3", "n3": "n2"}
    memo: dict[str, bool] = {}
    assert V.reaches_document("n1", parent, nodes, memo)
    assert not V.reaches_document("n2", parent, nodes, memo)
    assert memo == {"n0": True, "n1": True, "n2": False, "n3": False}


def test_a_long_hostile_chain_is_checked_in_linear_time():
    """20,000 Discarded nodes, each 'containing' the next, every span the whole document.
    A per-node walk up the chain would be 2 x 10^8 steps and a per-span byte map 2 x 10^9
    byte writes; the memoised walk and the sorted union take well under the bound."""
    import time

    doc = b"x " * 50000
    n = 20000
    nodes = [P.Node("n0", "Document", "document", (), origin="structural")]
    nodes += [P.Node(f"n{i}", "Discarded", "boilerplate", ((0, len(doc)),), origin="structural") for i in range(1, n)]
    edges = [P.Edge("e0", "Contains", "n0", "n1", origin="structural")]
    edges += [P.Edge(f"e{i}", "Contains", f"n{i}", f"n{i + 1}", origin="structural") for i in range(1, n - 1)]
    raw = P.dumps(graph(nodes, edges, doc))
    assert len(raw) > P.Limits().max_bytes       # the default size cap alone would stop it ...
    t = time.perf_counter()
    r = V.verify(raw, doc, SCHEMA, limits=P.Limits(max_bytes=len(raw)))   # ... so lift it
    assert time.perf_counter() - t < 10
    assert r.checks_failed() == {"V4"}           # a Discarded cannot contain a Discarded
    assert r.unaccounted_bytes == 0


@pytest.mark.parametrize("t", [[], {}, 1, None])
def test_v8_a_value_type_that_is_not_a_string(t):
    o = json.loads(P.dumps(graph()))
    valued(o, "quantity")["t"] = t
    assert_only(V.verify(json.dumps(o, sort_keys=True, separators=(",", ":")).encode(), DOC, SCHEMA), "V8")


def test_v7_refuses_long_value_spans_before_reading_them():
    doc = DOC + b" " + b"x" * 100
    calls = []

    def reader(kind, b):
        calls.append(len(b))
        return VAL.read_value(kind, b)

    nodes = swap_node("n3", spans=((0, len(doc)),))
    r = V.verify(P.dumps(graph(nodes, doc=doc)), doc, SCHEMA, read_value=reader)
    assert "V7" in r.checks_failed() and max(calls) <= V.MAX_VALUE_SPAN


def test_an_exception_in_a_check_is_a_failure_not_a_crash():
    def boom(kind, b):
        raise RuntimeError("reader bug")

    r = V.verify(P.dumps(graph()), DOC, SCHEMA, read_value=boom)
    assert not r.ok and r.checks_failed() == {"V8"}


# ---------------------------------------------------------------------------------------
# PG-3: rules pinned down so the Rust implementation can match Python on every input
# ---------------------------------------------------------------------------------------

@pytest.mark.parametrize("big", [1 << 63, -(1 << 63) - 1, 10 ** 30])
def test_v8_integers_outside_64_bits(big):
    o = json.loads(P.dumps(graph()))
    o["nodes"][2]["spans"][0][1] = big
    assert_only(V.verify(json.dumps(o, sort_keys=True, separators=(",", ":")).encode(), DOC, SCHEMA), "V8")


def test_the_64_bit_extremes_still_parse_and_fail_v1():
    for edge in ((1 << 63) - 1, -(1 << 63)):
        o = json.loads(P.dumps(graph()))
        o["edges"][0]["cue_spans"] = [[0, edge]] if edge > 0 else [[edge, 1]]
        o["edges"][0]["origin"] = "structural"
        r = V.verify(json.dumps(o, sort_keys=True, separators=(",", ":")).encode(), DOC, SCHEMA)
        assert r.checks_failed() == {"V1"}


@pytest.mark.parametrize("field", ["type", "kind", "id", "polarity"])
def test_v8_a_lone_surrogate_is_not_text(field):
    raw = P.dumps(graph()).replace(f'"{field}":"'.encode(), f'"{field}":"\\ud800'.encode(), 1)
    assert_only(V.verify(raw, DOC, SCHEMA), "V8")


def test_a_surrogate_pair_is_one_character():
    raw = P.dumps(graph()).replace(b'"type":"troponin_test"', b'"type":"\\ud83d\\ude00"')
    assert V.verify(raw, DOC, SCHEMA).checks_failed() == {"V5"}      # written back as the same escapes


@pytest.mark.parametrize("ident, number", [("n12", 12), ("e0", 0), ("n05", 5), ("x7", 7), ("n" + "9" * 40, int("9" * 40))])
def test_id_number(ident, number):
    assert P.id_number(ident) == number


@pytest.mark.parametrize("ident", ["n", "", "n-1", "n+1", "n 1", "n1_0", "n\u0665", "n1.0"])
def test_id_number_refuses_anything_but_ascii_digits(ident):
    with pytest.raises(ValueError):
        P.id_number(ident)


def test_an_id_without_a_number_has_no_canonical_form():
    nodes = swap_node("n10", id="n-1")
    edges = swap_edge("e9", dst="n-1")
    with pytest.raises(ValueError):
        P.dumps(graph(nodes, edges))
    raw = P.dumps(graph(nodes[:-1], edges))            # without the node, an edge may still name it
    assert V.verify(raw, DOC, SCHEMA).checks_failed() == {"V3"}


def test_schema_json_round_trip():
    text = SCHEMA.to_json()
    assert P.Schema.from_json(text) == SCHEMA
    assert P.Schema.from_json(text).to_json() == text
    assert text.endswith("}\n") and '"functional": [["result_of"]]' in text


@pytest.mark.parametrize("text", [
    "[]", '{"name":"x"}', '{"name":"x","types":{},"rels":{},"functional":[],"extra":1}',
    '{"name":"x","name":"y","types":{},"rels":{},"functional":[]}',
    '{"name":1,"types":{},"rels":{},"functional":[]}',
    '{"name":"x","types":[],"rels":{},"functional":[]}',
    '{"name":"x","types":{"Fact":["a","a"]},"rels":{},"functional":[]}',
    '{"name":"x","types":{"Fact":[1]},"rels":{},"functional":[]}',
    '{"name":"x","types":{"Fact":["a"]},"rels":{"r":{}},"functional":[]}',
    '{"name":"x","types":{"Fact":["a"]},"rels":{"r":[["a"]]},"functional":[]}',
    '{"name":"x","types":{"Fact":["a"]},"rels":{"r":[["a","a"],["a","a"]]},"functional":[]}',
    '{"name":"x","types":{"Fact":["a"]},"rels":{"r":[["a",1]]},"functional":[]}',
    '{"name":"x","types":{"Fact":["a"]},"rels":{"r":["ab"]},"functional":[]}',
    '{"name":"x","types":{"Fact":["a"]},"rels":{},"functional":[["r"]]}',
    '{"name":"x","types":{"Fact":["a"]},"rels":{},"functional":[["r","r"]]}',
    '{"name":"x","types":{"Fact":["a"]},"rels":{"Contains":[]},"functional":[]}',
    '{"name":"x","types":{"Phrase":["a"]},"rels":{},"functional":[]}',
    '{"name":"X-1","types":{},"rels":{},"functional":[]}',
    '{"name":"x","types":{"Fact":["a"]},"rels":{"r":[]},"functional":[]}',
])
def test_schema_from_json_is_strict(text):
    if text.endswith('"rels":{"r":[]},"functional":[]}'):
        assert P.Schema.from_json(text).rels == {"r": frozenset()}         # an empty relation is allowed
        return
    with pytest.raises(ValueError):
        P.Schema.from_json(text)


@pytest.mark.parametrize("text", [
    "[" * 200000 + "]" * 200000,                                         # a RecursionError before the cap
    '{"name":"x","types":{},"rels":{},"functional":[],"pad":"' + "a" * (1 << 20) + '"}',
    '{"name":"x","types":{"Fact":["a"]},"rels":{"r":[["a","\\ud800"]]},"functional":[]}',
    '{"name":"x\ud800","types":{},"rels":{},"functional":[]}',          # a str that is not UTF-8
])
def test_schema_from_json_caps_and_unicode_raise_value_error(text):
    with pytest.raises(ValueError):
        P.Schema.from_json(text)
