"""Tests for the ADJ110 rulebook: the Python reference on hand-built cases, the
comparison stage, the schema, and the equivalence harness's parsing and suites.

The cases are small structural graphs built for the tests, not VAERS data. The Adj-Lang
side runs only when ``ADJRUN`` names a built ``adjrun`` binary. The full equivalence run
is ``rulebook/equivalence.py``, and its results are in ``results/rulebook_equivalence.json``.
"""

from __future__ import annotations

import dataclasses
import os
import sys

import pytest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(HERE, "..", "pgraph"))

import pg as P  # noqa: E402
import verify as V  # noqa: E402

import compare as C  # noqa: E402
import equivalence as E  # noqa: E402
import myocarditis as R  # noqa: E402
import schema as S  # noqa: E402


def grade(build, age="twelve_plus"):
    b = E.Builder()
    build(b)
    return R.grade(*b.case(age))


# ---------------------------------------------------------------------------------------
# Myocarditis rows (README 6.4a)
# ---------------------------------------------------------------------------------------

def test_probable_needs_a_symptom_and_a_finding():
    def b(x):
        x.node("chest_pain")
        x.node("st_t_abnormality")
    d = grade(b)
    assert d["myocarditis"] == "probable" and ("ecg_myo", "n2") in d["support"]


def test_no_symptom_makes_it_subclinical():
    assert grade(lambda x: x.node("wall_motion_abnormality"))["myocarditis"] == "subclinical_probable"
    assert grade(lambda x: x.node("histology_myocarditis"))["myocarditis"] == "subclinical_confirmed"


def test_confirmed_by_mri_and_troponin_above_limit():
    def b(x):
        x.node("dyspnea")
        x.node("mri_consistent")
        E.add_troponin(x, "limit_gt")
    d = grade(b)
    assert d["myocarditis"] == "confirmed"
    assert {n for n, _ in d["support"]} >= {"trop_above", "trop_value", "trop_limit", "mri_myo", "symptom"}


def test_troponin_at_or_below_limit_is_not_above():
    for s in ("limit_eq", "limit_lt", "limit_other_unit"):
        d = grade(lambda x, s=s: (x.node("chest_pain"), E.add_troponin(x, s)))
        assert d["myocarditis"] == "not_a_case", s


def test_a_bare_troponin_number_abstains_only_when_it_could_decide():
    d = grade(lambda x: (x.node("chest_pain"), E.add_troponin(x, "value_only")))
    assert d["myocarditis"] == "insufficient:troponin_limit_unknown"
    # with an ECG finding the report is already probable: no abstention
    d = grade(lambda x: (x.node("chest_pain"), x.node("arrhythmia"), E.add_troponin(x, "value_only")))
    assert d["myocarditis"] == "probable" and d["upgrade_blocked"] == set()
    # with an MRI the only open question is the upgrade to confirmed
    d = grade(lambda x: (x.node("chest_pain"), x.node("mri_consistent"), E.add_troponin(x, "value_only")))
    assert d["myocarditis"] == "probable" and d["upgrade_blocked"] == {"troponin_limit_unknown"}


def test_elevated_word_counts_only_when_affirmed():
    assert grade(lambda x: (x.node("chest_pain"), E.add_troponin(x, "word")))["myocarditis"] == "probable"
    assert grade(lambda x: (x.node("chest_pain"), E.add_troponin(x, "word_denied")))["myocarditis"] == "not_a_case"
    d = grade(lambda x: (x.node("chest_pain"), E.add_troponin(x, "value_and_word")))
    assert d["myocarditis"] == "probable" and not any(n == "trop_unknown" for n, _ in d["support"])


def test_mentions_that_do_not_count():
    for p, m in (("denied", "present"), ("uncertain", "present"), ("affirmed", "past"),
                 ("affirmed", "family_history")):
        d = grade(lambda x, p=p, m=m: (x.node("chest_pain"), x.node("histology_myocarditis", p, m)))
        assert d["myocarditis"] == "not_a_case", (p, m)

    def other(x):
        x.node("chest_pain")
        x.other(x.node("histology_myocarditis"))
    assert grade(other)["myocarditis"] == "not_a_case"


def test_alternative_cause_rules_it_out_and_an_uncertain_one_abstains():
    d = grade(lambda x: (x.node("chest_pain"), x.node("st_elevation"), x.node("covid_infection")))
    assert d["myocarditis"] == "not_a_case" and any(n == "alternative" for n, _ in d["support"])
    d = grade(lambda x: (x.node("chest_pain"), x.node("st_elevation"), x.node("covid_infection", "uncertain")))
    assert d["myocarditis"] == "insufficient:alternative_cause_uncertain"
    # an uncertain alternative with no case to undo changes nothing
    assert grade(lambda x: x.node("covid_infection", "uncertain"))["myocarditis"] == "not_a_case"


def test_child_alternative_needs_age_under_12_and_two_different_symptoms():
    def two(x):
        x.node("vomiting")
        x.node("lethargy")
        x.node("st_elevation")
    assert grade(two, "under_12")["myocarditis"] == "probable"
    assert grade(two, "twelve_plus")["myocarditis"] == "subclinical_probable"
    assert grade(two, "unknown")["myocarditis"] == "subclinical_probable"

    def same(x):
        x.node("vomiting")
        x.node("vomiting")
        x.node("st_elevation")
    assert grade(same, "under_12")["myocarditis"] == "subclinical_probable"


def test_autopsy_route_to_confirmed():
    d = grade(lambda x: (x.node("autopsy"), x.node("histology_myocarditis")))
    assert d["myocarditis"] == "confirmed"


def test_unclear_findings_abstain_in_order():
    def ecg(x):
        x.node("chest_pain")
        x.edge("finding_of", x.node("untyped", "uncertain"), x.node("ecg"))
    assert grade(ecg)["myocarditis"] == "insufficient:finding_unclear"
    assert grade(lambda x: (x.node("chest_pain"), x.node("lge")))["myocarditis"] == "insufficient:mri_unclear"
    assert grade(lambda x: (x.node("lge"), x.node("mri_consistent")))["myocarditis"] == "subclinical_probable"


def test_pericarditis_needs_two_distinct_criteria_and_myopericarditis_needs_both():
    assert grade(lambda x: (x.node("chest_pain"), x.node("chest_pressure")))["pericarditis"] == "not_a_case"
    d = grade(lambda x: (x.node("pleuritic_pain"), x.node("pr_depression")))
    assert d["pericarditis"] == "case" and not d["myopericarditis"]
    d = grade(lambda x: (x.node("chest_pain"), x.node("st_elevation")))
    assert d["pericarditis"] == "case" and d["myocarditis"] == "probable" and d["myopericarditis"]


# ---------------------------------------------------------------------------------------
# The comparison stage on a verified graph
# ---------------------------------------------------------------------------------------

DOC = b"Troponin 0.050 ng/mL (ref 0.04 ng/mL), later 30 ng/L."


def sp(w: bytes):
    i = DOC.index(w)
    return (i, i + len(w))


def troponin_graph(limit_text=b"0.04 ng/mL", limit_value=None):
    q = {"t": "quantity", "mag": "0.050", "unit": "ng_per_ml"}
    lv = limit_value or {"t": "quantity", "mag": "0.04", "unit": "ng_per_ml"}
    nodes = [P.Node("n0", "Document", "document", (), origin="structural"),
             P.Node("n1", "Sentence", "sentence", ((0, len(DOC)),), origin="structural"),
             P.Node("n2", "Fact", "troponin_test", (sp(b"Troponin"),)),
             P.Node("n3", "Quantity", "result_value", (sp(b"0.050 ng/mL"),), value=q),
             P.Node("n4", "Quantity", "reference_limit", (sp(limit_text),), value=lv)]
    edges = [P.Edge("e0", "Contains", "n0", "n1", origin="structural")]
    edges += [P.Edge(f"e{i}", "Contains", "n1", f"n{i + 1}", origin="structural") for i in (1, 2, 3)]
    edges += [P.Edge("e4", "result_of", "n3", "n2", origin="structural"),
              P.Edge("e5", "limit_of", "n4", "n3", (sp(b"ref"),))]
    r = V.verify(P.dumps(P.Graph.for_document(DOC, nodes, edges)), DOC, S.SCHEMA)
    assert r.ok, r.failures
    return r.verified


def test_compare_is_exact_and_refuses_other_units():
    v = troponin_graph()
    assert C.compare(v) == [("n3", "n4", "gt")]
    assert C.lower_cmp("c0", C.compare(v)) == ["relate cmp(c0, n3, n4, gt)"]
    with pytest.raises(ValueError):
        C.lower_cmp("c0)\nrelate x(", C.compare(v))
    v = troponin_graph(b"30 ng/L", {"t": "quantity", "mag": "30", "unit": "ng_per_l"})
    assert C.compare(v) == []
    with pytest.raises(TypeError):
        C.compare("not verified")


@pytest.mark.parametrize("bad", ["C0", "c0), evil(x", "", "0c"])
def test_lower_cmp_checks_the_document_atom(bad):
    with pytest.raises(ValueError):
        C.lower_cmp(bad, [("n3", "n4", "gt")])


@pytest.mark.parametrize("fact", [("n3), evil(x", "n4", "gt"), ("n3", "e4", "gt"), ("n3", "n4", "gt), evil(x")])
def test_lower_cmp_checks_ids_and_the_relation(fact):
    """The ids and the relation are checked again before they reach program text (PG-3
    security review), as the document atom is."""
    assert C.lower_cmp("c0", [("n3", "n4", "gt")]) == ["relate cmp(c0, n3, n4, gt)"]
    with pytest.raises(ValueError):
        C.lower_cmp("c0", [fact])


def test_grade_from_a_verified_graph():
    d = R.from_verified(troponin_graph(), "twelve_plus", C.compare(troponin_graph()))
    assert d["myocarditis"] == "subclinical_probable"
    assert {("trop_above", "n2"), ("trop_value", "n3"), ("trop_limit", "n4")} <= d["support"]


def test_a_sectioned_graph_grades_as_its_flat_graph():
    """PG-1.1: the same mentions under a ``lab_data`` Section (README 5.3 layout) give the
    same grade, support and comparisons; the Section is structure, not evidence."""
    header = b"LAB_DATA:\n"
    doc = header + DOC + b"\n"
    shift = len(header)
    flat = troponin_graph()
    nodes = [P.Node("n0", "Document", "document", (), origin="structural"),
             P.Node("n9", "Section", "lab_data", ((shift, shift + len(DOC)),), origin="structural")]
    nodes += [dataclasses.replace(n, spans=tuple((s + shift, e + shift) for s, e in n.spans))
              for n in flat.graph.nodes if n.kind != "Document"]
    edges = [dataclasses.replace(e, src="n9") if e.id == "e0" else
             dataclasses.replace(e, cue_spans=tuple((s + shift, t + shift) for s, t in e.cue_spans))
             for e in flat.graph.edges]
    edges.append(P.Edge("e9", "Contains", "n0", "n9", origin="structural"))
    r = V.verify(P.dumps(P.Graph.for_document(doc, nodes, edges)), doc, S.SCHEMA)
    assert r.ok, r.failures
    sectioned = R.from_verified(r.verified, "twelve_plus", C.compare(r.verified))
    assert sectioned == R.from_verified(flat, "twelve_plus", C.compare(flat))
    assert C.compare(r.verified) == C.compare(flat)


def test_schema_vocabulary_is_closed_and_disjoint():
    assert S.SCHEMA.kind_of("troponin_test") == "Fact" and S.SCHEMA.kind_of("result_value") == "Quantity"
    assert S.SCHEMA.kind_of("lab_data") == "Section" and S.SCHEMA.types["Section"] == frozenset(S.SECTIONS)
    assert len(set(S.MENTIONS)) == len(S.MENTIONS)


# ---------------------------------------------------------------------------------------
# The harness
# ---------------------------------------------------------------------------------------

def test_parse_answers_and_double_outputs():
    lines = ["myo(c0, insufficient_mri_unclear)", "peri(c0, not_a_case)", "support(c0, mri_unclear, n1)",
             "myo(c1, probable)", "peri(c1, case)", "myoperi(c1)", "upgrade_blocked(c1, troponin_limit_unknown)"]
    a, b = E.parse_answers(lines, 2)
    assert a[0] == "insufficient:mri_unclear" and a[4] == frozenset({("mri_unclear", "n1")})
    assert b[2] is True and b[3] == frozenset({"troponin_limit_unknown"})
    with pytest.raises(ValueError):
        E.parse_answers(["myo(c0, probable)", "myo(c0, confirmed)"], 1)
    with pytest.raises(ValueError):
        E.parse_answers(["peri(c0, case)", "peri(c0, not_a_case)"], 1)
    with pytest.raises(ValueError):
        E.parse_answers(["surprise(c0)"], 1)


def test_suites_are_deterministic_and_cover_every_output():
    s1, s2 = E.suites(300), E.suites(300)
    assert [len(v) for v in s1.values()] == [len(v) for v in s2.values()]
    assert E.comparable(R.grade(*s1["random"][7])) == E.comparable(R.grade(*s2["random"][7]))
    outs = {R.grade(*c)["myocarditis"] for v in s1.values() for c in v}
    assert outs == {"confirmed", "probable", "subclinical_confirmed", "subclinical_probable", "not_a_case",
                    "insufficient:alternative_cause_uncertain", "insufficient:troponin_limit_unknown",
                    "insufficient:finding_unclear", "insufficient:mri_unclear"}


def test_break_rulebook_needs_the_line():
    rb = open(os.path.join(HERE, "myocarditis.adj"), encoding="utf-8").read()
    assert "pleuritic_pain" not in E.break_rulebook(rb).split("peri_chest_type")[1].split("\n")[0]
    with pytest.raises(ValueError):
        E.break_rulebook("no such line")


ADJRUN = os.environ.get("ADJRUN")


@pytest.mark.skipif(not ADJRUN, reason="set ADJRUN to a built adjrun binary")
def test_adj_lang_agrees_on_a_slice_and_the_control_fails():
    rb = open(os.path.join(HERE, "myocarditis.adj"), encoding="utf-8").read()
    run = E.subprocess_runner(ADJRUN)
    cases = E.troponin()[:120] + E.random_cases(120)
    assert E.compare(rb, cases, run)["mismatch"] == 0
    peri = [c for c in E.singles() if c[0].get("n1", ("",))[0] == "pleuritic_pain"][:5]
    b = E.Builder()
    b.node("pleuritic_pain")
    b.node("pericardial_rub")
    assert E.compare(E.break_rulebook(rb), peri + [b.case("unknown")], run)["mismatch"] >= 1
