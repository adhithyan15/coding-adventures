"""test_synth.py -- independent checks on the template tier (run: python3 -m pytest -q, or directly).

The generator labels by construction, so the dangerous failure is a *systematic*
one (a key->fact map that drifts, as happened once during development: fragments
were numbered before being shuffled, every byte range was exact and every label
was wrong).  Byte verification cannot see that.  These tests re-derive the
label from the *text* using a second route: every labelled quote must match a
template body registered for exactly that (predicate, polarity).
"""

from __future__ import annotations

import re

import synth
import templates as T
from common import MARK, canonicalize

SLOT = re.compile(r"\{[a-zA-Z_0-9]+\}")


def _body_regex(tpl: str) -> re.Pattern:
    body = MARK.search(tpl).group(2)
    parts = SLOT.split(body)
    return re.compile("^" + ".+?".join(re.escape(canonicalize(p)) for p in parts) + "$", re.I)


def _registry() -> dict[tuple[str, str], list[re.Pattern]]:
    reg: dict[tuple[str, str], list[re.Pattern]] = {}
    for p, tpls in T.PRESENT.items():
        reg[(p, "present")] = [_body_regex(t) for t in tpls]
    for p, tpls in T.NEGATED.items():
        reg[(p, "negated")] = [_body_regex(t) for t in tpls]
    for p in ("symptom_quality(radiates_left_arm)", "symptom_quality(radiates_both_arms)"):
        reg[(p, "negated")] += [_body_regex(t) for t in T.NEGATED_BOTH_ARMS]
    reg[("unmapped", "present")] = [_body_regex(t) for v in T.UNMAPPED_PRESENT.values() for t in v]
    reg[("unmapped", "negated")] = [_body_regex(t) for t in T.UNMAPPED_NEGATED]
    reg[("unmapped", "pending")] = [_body_regex(t) for t in T.UNMAPPED_PENDING]
    return reg


def test_every_label_matches_a_template_for_its_own_predicate():
    reg = _registry()
    recs, _ = synth.build_templates(600, 7)
    bad = []
    for r in recs:
        for f in r["facts"]:
            pats = reg.get((f["predicate"], f["polarity"]), [])
            if not any(p.match(f["quote"]) for p in pats):
                bad.append((r["id"], f["predicate"], f["polarity"], f["quote"]))
            assert r["text"].encode()[f["byte_start"]:f["byte_end"]].decode() == f["quote"]
    assert not bad, bad[:5]


def test_templates_have_exactly_one_span():
    for tbl in (T.PRESENT, T.NEGATED, T.ITEM_PMH):
        for p, tpls in tbl.items():
            assert p in synth.PREDICATES, p
            for t in tpls:
                assert t.count("[[") == 1 and t.count("]]") == 1, t
    for group in (T.NEGATED_BOTH_ARMS, T.UNMAPPED_NEGATED, T.UNMAPPED_PENDING):
        for t in group:
            assert t.count("[[") == 1, t
    for v in T.UNMAPPED_PRESENT.values():
        for t in v:
            assert t.count("[[") == 1, t


def test_filler_has_no_clinical_concept():
    banned = re.compile(r"pain|breath|sweat|nause|vomit|troponin|ecg|ekg|bp|hr|smok|diabet|hypert|"
                        r"pressure|tachy|arm|ST ", re.I)
    for f in T.FILLER:
        assert not banned.search(f), f


def test_determinism():
    a, _ = synth.build_templates(50, 3)
    b, _ = synth.build_templates(50, 3)
    assert [r["text_sha256"] for r in a] == [r["text_sha256"] for r in b]


if __name__ == "__main__":
    for name, fn in list(globals().items()):
        if name.startswith("test_"):
            fn()
            print("ok", name)
