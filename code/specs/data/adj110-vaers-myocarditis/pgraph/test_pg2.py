"""Tests for pg2_equivalence.py's helpers: offsets, cue location and the per-report
graph. Fixture strings are short structural sentences written for the tests. They are
test inputs, not training data. The full run needs ADJ109's dev reports and adjrun, so
it lives in results/pg2_equivalence.json rather than here. A small end-to-end run with
a fixture report runs when ``ADJRUN`` is set.
"""

from __future__ import annotations

import os
import sys

import pytest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)

import adj109_view as A  # noqa: E402
import pg as P  # noqa: E402
import pg2_equivalence as E  # noqa: E402
import verify as V  # noqa: E402


def test_offsets_round_trip_through_multibyte_text():
    text = "Fièvre; patient admitted."
    doc = text.encode()
    for c in range(len(text) + 1):
        assert E.char_offset(doc, E.byte_offset(text, c)) == c


def fact(text: str, word: str, **kw) -> dict:
    i = text.index(word)
    f = {"kind": "death", "polarity": "affirmed", "subject": "patient", "timing": "unknown", "setting": "none",
         "span": [len(text[:i].encode()), len(text[:i + len(word)].encode())], "cues": {}}
    f.update(kw)
    return f


@pytest.mark.parametrize("cues,field,setting,expected", [
    ({"subject": "mother"}, "subject", "none", "mother"),
    ({"timing": "hx of"}, "timing", "none", r"hx\W+of"),
    ({"timing": "year 2010 < 2021"}, "timing", "none", "2010"),
    ({"setting": "admitted to the ER/ED"}, "setting", "er", r"er|ed|emergency"),
    ({"setting": "admitted for observation"}, "setting", "observation", "observation"),
    ({}, "subject", "none", None),
])
def test_cue_pattern(cues, field, setting, expected):
    f = {"cues": cues, "setting": setting}
    assert E.cue_pattern(f, field) == expected


def test_locate_cue_picks_the_occurrence_nearest_the_mention():
    text = "Mother fine. Her mother had a stroke; her mother died."
    doc = text.encode()
    so = E.sentence_of_factory(text, doc)
    f = fact(text, "died", subject="other", cues={"subject": "mother"})
    [(s, e)] = E.locate_cue(text, doc, f, "subject", so)
    assert doc[s:e] == b"mother" and s == text.rindex("mother")


def test_locate_cue_stays_in_the_sentence_and_on_word_boundaries():
    text = "Her mother was fine. Grandmothers died."
    doc = text.encode()
    so = E.sentence_of_factory(text, doc)
    f = fact(text, "died", subject="other", cues={"subject": "mother"})
    assert E.locate_cue(text, doc, f, "subject", so) == []        # "mother" is in another sentence


def test_report_graph_verifies_and_views_back():
    text = "Her mother died in 2010. Patient was admitted to the ER. No hospitalization required."
    doc, facts, g = E.report_graph(text, 2021)
    assert facts, "the ADJ109 lexicon should find mentions in the fixture"
    r = V.verify(P.dumps(g), doc, A.SCHEMA)
    assert r.ok, r.failures
    assert E.decision(A.view(r.verified)) == E.decision(facts)
    origins = {e.origin for e in g.edges if e.rel != "Contains"}
    assert origins <= {"extracted"}


ADJRUN = os.environ.get("ADJRUN")


@pytest.mark.skipif(not ADJRUN, reason="set ADJRUN to a built adjrun binary")
def test_run_on_fixture_reports_is_equivalent_and_detects_the_control():
    reports = [{"text": "Her mother died in 2010. Patient was admitted to the ER.", "vax_year": 2021},
               {"text": "Patient was not hospitalized. The patient died.", "vax_year": 2021},
               {"text": "Nothing to report.", "vax_year": 2021}]
    rb = open(os.path.join(E.ADJ109, "rulebook", "seriousness.adj"), encoding="utf-8").read()
    out = E.run(reports, E.subprocess_runner(ADJRUN), rb, A.view_rules())
    assert out["equivalent"] and out["control_detected"]
    assert out["graphs_verified"] == 3
