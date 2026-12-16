"""test_phee.py -- PHEE conversion on hand-built records (non-ASCII offsets, role map, logging)."""

from __future__ import annotations

import collections

import ingest_phee as P
from common import verify_record

TEXT = "Un patient de 54 ans, café-dépendant, a développé une éruption après ibuprofène 400 mg oral."


def span(sub, text=TEXT, role=None):
    s = text.index(sub)
    d = {"text": sub, "start": s, "end": s + len(sub)}
    if role:
        d["role"] = role
    return d


def rec(events, text=TEXT):
    return {"input": text, "output": {"events": events}}


def run(r, log=None):
    log = log if log is not None else collections.Counter()
    return P.convert_record(r, "train", 0, log), log


AE = {"adverse event": [{"trigger": span("après"), "arguments": [
    span("ibuprofène", role="Treatment.Drug"), span("éruption", role="Effect"), span("54 ans", role="Subject.Age"),
    span("400 mg", role="Treatment.Dosage"), span("oral", role="Treatment.Route"),
    span("ibuprofène", role="Treatment"), span("Un patient", role="Subject"), span("café", role="Subject.Race")]}]}


def test_character_offsets_become_byte_offsets_and_verify():
    r, log = run(rec(AE))
    assert r and verify_record(r) == []
    raw = TEXT.encode()
    for f in r["facts"]:
        assert raw[f["byte_start"]:f["byte_end"]].decode() == f["quote"]
    # the accented text means byte offsets differ from character offsets for later spans
    f = next(f for f in r["facts"] if f["predicate"] == "route")
    assert f["byte_start"] != TEXT.index("oral")


def test_role_mapping_dedup_and_link_args():
    r, log = run(rec(AE))
    preds = collections.Counter(f["predicate"] for f in r["facts"])
    assert preds == {"drug_mention": 1, "ae_mention": 1, "subject_age": 1, "dose": 1, "route": 1, "drug_ae_link": 1}
    link = next(f for f in r["facts"] if f["predicate"] == "drug_ae_link")
    by = {f["id"]: f for f in r["facts"]}
    assert by[link["args"]["drugs"][0]]["quote"] == "ibuprofène" and by[link["args"]["events"][0]]["quote"] == "éruption"
    assert link["quote"] == "après"
    assert log["unmapped:Subject.Race"] == 1 and log["unmapped:Subject"] == 1 and log["unmapped:Treatment"] == 1


def test_potential_therapeutic_event_is_not_an_adverse_event():
    ev = {"potential therapeutic event": [{"trigger": span("après"), "arguments": [
        span("ibuprofène", role="Treatment.Drug"), span("éruption", role="Effect")]}]}
    r, log = run(rec(ev))
    assert [f["predicate"] for f in r["facts"]] == ["drug_mention"]
    assert r["facts"][0]["value"] == "therapeutic"
    assert log["unmapped:potential therapeutic event/Effect"] == 1 and log["unmapped:potential therapeutic event/trigger"] == 1


def test_wrong_char_offsets_are_logged_and_dropped_not_repaired():
    bad = span("ibuprofène", role="Treatment.Drug")
    bad["start"] += 1
    bad["end"] += 1
    r, log = run(rec({"adverse event": [{"trigger": span("après"), "arguments": [bad, span("éruption", role="Effect")]}]}))
    assert log["char_span_text_mismatch"] == 1
    assert all(f["predicate"] != "drug_mention" for f in r["facts"])


def test_record_without_mappable_facts_is_dropped_and_counted():
    r, log = run(rec({}))
    assert r is None and log["records_without_mappable_facts"] == 1


def test_event_without_drug_makes_no_link():
    ev = {"adverse event": [{"trigger": span("après"), "arguments": [span("éruption", role="Effect")]}]}
    r, log = run(rec(ev))
    assert all(f["predicate"] != "drug_ae_link" for f in r["facts"])
    assert log["ae_event_without_drug_or_effect_no_link"] == 1


def test_cue_regexes_fire_on_obvious_cases():
    cue = P.CUE_RE
    assert cue["dechallenge"].search("The drug was discontinued")
    assert cue["rechallenge"].search("positive rechallenge")
    assert cue["placebo"].search("placebo group")
    assert not cue["rechallenge"].search("The patient developed a rash")
    assert cue["causality_scale"].search("Naranjo score was 6")
