"""test_agreement.py -- negative controls for the quote verifier and the agreement rule.

A checker that has never been shown a bad input has not been tested, so each
test feeds the verifier something wrong and requires it to refuse.
"""

from __future__ import annotations

import label_real
from common import agree, canonicalize, clean_facts, parse_markers, verify_span

TEXT = canonicalize("A 62-year-old man.  He denies diaphoresis. Troponin pending.\r\nECG shows ST elevation.")
CANON = TEXT.encode()


def test_canonicalize_is_idempotent_and_normalises():
    assert "  " not in TEXT and "\r" not in TEXT
    assert canonicalize(TEXT) == TEXT


def test_hallucinated_quote_is_dropped():
    ok, bad = clean_facts([{"p": "pmh(smoker)", "n": "present", "q": "current smoker"}], CANON)
    assert not ok and bad[0]["why"] == "quote_not_in_text"


def test_near_miss_quote_is_dropped():
    # case differs by one letter: exact bytes, not fuzzy matching
    ok, bad = clean_facts([{"p": "associated_symptom(diaphoresis)", "n": "negated", "q": "denies Diaphoresis"}], CANON)
    assert not ok and bad


def test_out_of_vocab_becomes_unmapped():
    ok, _ = clean_facts([{"p": "made_up(thing)", "n": "present", "q": "He denies diaphoresis"}], CANON)
    assert ok[0]["p"] == "unmapped"


def test_pending_only_on_unmapped():
    ok, bad = clean_facts([{"p": "biomarker(troponin_dynamic_rise)", "n": "pending", "q": "Troponin pending"}], CANON)
    assert not ok and bad[0]["why"] == "pending_on_predicate"


def _f(p, n, q):
    ok, _ = clean_facts([{"p": p, "n": n, "q": q}], CANON)
    return ok[0]


def test_agreement_requires_same_predicate_polarity_and_overlap():
    a = [_f("associated_symptom(diaphoresis)", "negated", "denies diaphoresis")]
    same = [_f("associated_symptom(diaphoresis)", "negated", "He denies diaphoresis")]
    kept, dis = agree(a, same)
    assert len(kept) == 1 and not dis
    assert kept[0]["end"] - kept[0]["start"] == len("denies diaphoresis")  # shorter span wins
    flipped = [_f("associated_symptom(diaphoresis)", "present", "denies diaphoresis")]
    kept, dis = agree(a, flipped)
    assert not kept and len(dis) == 2  # negation disagreement is a disagreement
    other = [_f("symptom_quality(sharp)", "present", "denies diaphoresis")]
    assert not agree(a, other)[0]
    far = [_f("associated_symptom(diaphoresis)", "negated", "ST elevation")]
    assert not agree(a, far)[0]


def test_one_to_one_matching():
    a = [_f("ecg(new_st_elevation)", "present", "ST elevation"),
         _f("ecg(new_st_elevation)", "present", "ECG shows ST elevation")]
    b = [_f("ecg(new_st_elevation)", "present", "ST elevation")]
    kept, dis = agree(a, b)
    assert len(kept) == 1 and len(dis) == 1


def test_marker_stripping_offsets_with_multibyte():
    text, spans = parse_markers("Café: [[1|no chest pain]] and [[2|± sweating]].")
    b = text.encode()
    assert all(verify_span(b, s.start, s.end, s.text) for s in spans)
    assert b[spans[1].start:spans[1].end].decode() == "± sweating"


def test_section_heuristic():
    xml = b"""<?xml version="1.0"?><!DOCTYPE article SYSTEM "x.dtd"><article><body>
    <sec><title>Introduction</title><p>Background text.</p></sec>
    <sec><title>Case presentation</title><p>A 55-year-old woman had chest pain <xref>1</xref>. She denied dyspnea.</p></sec>
    <sec><title>Discussion</title><p>Discussion text must not appear.</p></sec></body></article>"""
    text, log = label_real.presentation_text(label_real.parse_jats(xml))
    assert "denied dyspnea" in text and "Discussion text" not in text and "Background" not in text
    assert "1" not in text.split("pain")[1][:4]  # citation marker dropped
    assert log["method"] == "titled_sections"


def test_sanity_rule_catches_agreed_wrong_age():
    from common import sanity_reject

    assert sanity_reject("demographic(age_under_40)", "present", "46-year-old")
    assert sanity_reject("demographic(age_under_40)", "present", "young")
    assert sanity_reject("demographic(age_over_55)", "present", "55-year-old")
    assert sanity_reject("demographic(age_over_55)", "present", "56-year-old") is None
    assert sanity_reject("demographic(age_under_40)", "present", "39 yo") is None


if __name__ == "__main__":
    for n, fn in list(globals().items()):
        if n.startswith("test_"):
            fn()
            print("ok", n)
