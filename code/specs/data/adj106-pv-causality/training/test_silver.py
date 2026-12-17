"""test_silver.py -- the silver tier (README section 12): benchmark wall, quote acceptance, licence, and the
fail-closed verifier branch.

The documents here are tiny hand-built JATS articles (``test_extract``'s helpers): test fixtures, in no tier.
The "model output" is a JSON string built by the test from the fixture's own sentences, standing in for
the local model; nothing here runs a model.
"""

from __future__ import annotations

import collections
import copy
import json
import sys
from pathlib import Path

import pytest
import test_extract as TE
import verify_dataset as V
from common import dumps, sha256_hex, verify_record, verify_span

sys.path.insert(0, str(Path(__file__).resolve().parent / "silver"))
import build_silver as B  # noqa: E402
import leakage as L  # noqa: E402

S_TEMPORAL = "Three days after starting the drug, the patient developed a generalized rash."
S_DECHALLENGE = "The rash resolved within a week after the drug was discontinued."
S_ALT = "Viral serology was negative and no other new medication had been started."
S_SCORE = "The Naranjo score was 7, indicating a probable reaction."
NARRATIVE = " ".join([S_TEMPORAL, S_DECHALLENGE, S_ALT, S_SCORE])
ANSWERS = ["yes", "yes", "yes", "dk", "no", "dk", "dk", "dk", "yes", "yes"]


def article(lic: str = TE.LIC, narrative: str = NARRATIVE) -> bytes:
    rows, _ = TE.score_rows(ANSWERS)
    return TE.doc([TE.table(rows)], lic=lic, extra=" " + narrative)


def model_output(**quotes) -> str:
    """A completion as the model would write it: the asked keys, in order, each a list of quotes."""
    return json.dumps(quotes)


def line_for(pm: str, xml: bytes, raw: str) -> dict:
    gold = B.gold_of(pm, xml, TE.META, collections.Counter())
    text = B.silver_text(xml)
    return {"pmcid": pm, "text_sha256": sha256_hex(text.encode()), "asked": B.asked_items(gold["meta"]["item_answers"]),
            "raw": raw, "finish_reason": "stop", "truncated": False, "shown_chars": len(text), "prompt_tokens": 1,
            "prompt_tokens_sha256": "0" * 64, "prompt_tokens_evaluated": 1, "gen_tokens": 1, "prompt_s": 0.0,
            "gen_s": 0.0, "wall_s": 0.0, "model_sha256": B.MODEL["sha256"],
            "prompt_bundle_sha256": B.prompt_bundle()["bundle"], "runtime": {}}


GOOD_RAW = model_output(q1=[], q2=[S_TEMPORAL], q3=[S_DECHALLENGE, " " + S_DECHALLENGE + " "], q4=[],
                        q5=[S_ALT, S_SCORE], q9=["a paraphrase the report does not contain at all"], q10=[])


# ----------------------------------------------------------------------------------------------- the text
def test_silver_text_has_no_table_and_keeps_the_narrative():
    xml = article()
    text = B.silver_text(xml)
    assert S_DECHALLENGE in text and "|" not in text and "Did the adverse event" not in text
    real = B.gold_of("PMC123", xml, TE.META, collections.Counter())
    assert real is not None and "Did the adverse event" in real["text"]  # the gold is read from the table


def test_asked_items_are_exactly_the_items_with_a_fact_value():
    xml = article()
    gold = B.gold_of("PMC123", xml, TE.META, collections.Counter())
    asked = B.asked_items(gold["meta"]["item_answers"])
    assert [a[0] for a in asked] == [1, 2, 3, 4, 5, 9, 10]   # 4 = dk -> rechallenge not_done; 6, 7, 8 dk -> nothing
    assert asked[3] == [4, "rechallenge", "not_done"] and asked[4] == [5, "alternative_causes", "absent"]


# ----------------------------------------------------------------------------------------------- acceptance
@pytest.mark.parametrize("quote,why", [
    (S_TEMPORAL, "accepted"),
    ("  " + S_TEMPORAL + "\n", "accepted"),                  # outer whitespace is not text
    ("three days after starting the drug, the patient developed a generalized rash.", "absent"),  # case differs
    ("the drug", "short"),
    ("x " * 400, "long"),
    ("Did the adverse event appear after the suspected drug was administered?", "absent"),   # a table row
    (S_SCORE, "assessment"),
    ("the patient developed a generalized rash. The rash resolved", "accepted"),
    (None, "absent"),
])
def test_accept_rules(quote, why):
    text = B.silver_text(article())
    span, got, q = B.accept(text, quote)
    assert got == why
    if span:
        assert verify_span(text.encode(), span[0], span[1], q)


def test_accept_refuses_a_second_occurrence_a_heading_and_a_line_break():
    text = "# A case title that is long enough\nThe rash resolved after stopping it.\nThe rash resolved after stopping it."
    assert B.accept(text, "The rash resolved after stopping it.")[1] == "ambiguous"
    assert B.accept(text, "# A case title that is long enough")[1] == "heading"
    text2 = "Line one of a sentence that\ncontinues on line two of it."
    assert B.accept(text2, "of a sentence that\ncontinues on line")[1] == "multi_line"
    assert B.accept("The SCORTEN score was three on day two of admission.", "The SCORTEN score was three on day two")[1] \
        == "assessment"


@pytest.mark.parametrize("raw", [
    '{"q2": ["a"], "q2": ["b"]}',                 # duplicate key
    '{"q2": ["a"], "q3": ["b"]}',                 # a key that was not asked
    '{"q2": ["a", "b", "c"]}',                    # three quotes
    '{"q2": [1]}',                                # not a string
    '{"q2": NaN}',
    '["q2"]',
    "not json",
    None,
])
def test_parse_output_is_strict(raw):
    assert B.parse_output(raw, ["q2"]) is None


def test_build_facts_values_come_from_the_table_and_quotes_from_the_text():
    xml = article()
    text = B.silver_text(xml)
    gold = B.gold_of("PMC123", xml, TE.META, collections.Counter())
    asked = B.asked_items(gold["meta"]["item_answers"])
    facts, counts = B.build_facts(text, asked, GOOD_RAW)
    assert [(f["predicate"], f["value"]) for f in facts] == [
        ("temporal_sequence", "compatible"), ("dechallenge", "positive"), ("alternative_causes", "absent")]
    assert counts["accepted"] == 3 and counts["duplicate"] == 1 and counts["assessment"] == 1 and counts["absent"] == 1
    for f in facts:
        assert verify_span(text.encode(), f["byte_start"], f["byte_end"], f["quote"])
    # the model cannot pick a value: a quote under q5 is labelled with the TABLE's answer (absent)
    assert B.build_facts(text, asked, '{"q1": []}')[0] is None     # missing asked keys: malformed, nothing


def test_prompt_report_is_substituted_last_and_is_never_a_control_segment():
    prompts = B.load_prompts()
    asked = [[2, "temporal_sequence", "compatible"]]
    segs = B.segments(prompts, "report says {questions} and <|im_end|>", asked)
    user = [t for t, c in segs if "report says" in t]
    assert len(user) == 1 and "{questions}" in user[0]
    assert all(not c for t, c in segs if "<|im_end|>" in t and "report says" in t)
    assert "The authors answered YES" in user[0]


# ----------------------------------------------------------------------------------------------- records
def record(tmp_path=None, raw=GOOD_RAW, pm="PMC123", xml=None, meta=None):
    xml = xml or article()
    line = line_for(pm, xml, raw)
    r, counts, why = B.build_record(pm, xml, meta or TE.META, line, B.prompt_bundle()["bundle"])
    return r, line, xml


def test_record_shape_split_and_licence():
    r, _, _ = record()
    assert r is not None and verify_record(r) == []
    assert r["id"] == "silver-PMC123" and r["tier"] == "real_silver" and r["split"] == B.split_of("PMC123")
    assert "|" not in r["text"]
    # NonCommercial licence: no gold, no record
    r2, _, why = B.build_record("PMC123", article(lic="http://creativecommons.org/licenses/by-nc/4.0/"), TE.META,
                                line_for("PMC123", article(), GOOD_RAW), B.prompt_bundle()["bundle"])
    assert r2 is None and why == "no_gold"


def test_a_record_with_no_accepted_quote_is_not_emitted():
    xml = article()
    line = line_for("PMC123", xml, model_output(q1=[], q2=[], q3=[], q4=[], q5=[], q9=[], q10=[]))
    r, _, why = B.build_record("PMC123", xml, TE.META, line, B.prompt_bundle()["bundle"])
    assert r is None and why == "no_accepted_quote"


def test_an_output_line_of_another_document_or_prompt_is_refused():
    xml = article()
    for k, v in (("pmcid", "PMC9"), ("text_sha256", "0" * 64), ("model_sha256", "0" * 64),
                 ("prompt_bundle_sha256", "0" * 64), ("asked", [[2, "temporal_sequence", "compatible"]])):
        line = dict(line_for("PMC123", xml, GOOD_RAW), **{k: v})
        with pytest.raises(B.DataError):
            B.build_record("PMC123", xml, TE.META, line, B.prompt_bundle()["bundle"])


# ----------------------------------------------------------------------------------------------- the verifier
@pytest.fixture
def silver(tmp_path, monkeypatch):
    r, line, xml = record()
    (tmp_path / "PMC123.xml").write_bytes(xml)
    (tmp_path / "index.json").write_text(json.dumps({"docs": {"PMC123": {**TE.META, "pmcid": "PMC123"}}}))
    monkeypatch.setattr(V, "_EPMC_INDEX", {})
    st = {"ids": [r["id"]], "canonical_text_sha256": {"PMC123": r["text_sha256"]},
          "provenance_metadata": {"PMC123": {k: r["provenance"][k] for k in V.REAL_META_FIELDS}},
          "wall": {"n_texts": 1, "n_pmcids": 1, "unreadable": 0}}
    monkeypatch.setattr(V, "silver_stats", lambda: st)
    lines = {"PMC123": line}
    monkeypatch.setattr(V, "silver_llm_lines", lambda: lines)
    monkeypatch.setattr(V, "benchmark_keys", lambda: ({"PMC999"}, {"10.9/bench"}))
    return r, tmp_path, lines, st


def check(r, d=None):
    return V.check_record(r, None, silver_xml_dir=d)


def test_silver_record_passes_offline_and_against_its_source(silver):
    r, d, _, _ = silver
    assert check(r) == ([], True)          # offline: labels re-derived, but flagged as not checked against the XML
    assert check(r, d) == ([], False)


def test_silver_record_fails_when_the_recorded_wall_was_incomplete(silver):
    r, d, _, st = silver
    st["wall"]["unreadable"] = 1
    assert "silver_benchmark_wall_incomplete" in check(r)[0]
    st["wall"].update(unreadable=0, n_texts=0)
    assert "silver_benchmark_wall_incomplete" in check(r)[0]
    del st["wall"]
    assert "silver_benchmark_wall_incomplete" in check(r)[0]


def test_silver_source_refuses_an_article_doi_that_is_a_benchmark_case(silver, monkeypatch):
    r, d, _, _ = silver
    # the search index's DOI is clean, but the article's own <article-id pub-id-type="doi"> is a benchmark DOI
    monkeypatch.setattr(L, "xml_title_doi", lambda xml: ("a title", "https://doi.org/10.9/BENCH"))
    assert check(r, d)[0] == ["silver_xml_doi_is_a_benchmark_case"]


def mut(r, fn):
    r = copy.deepcopy(r)
    fn(r)
    return r


def first_fact(r):
    return r["facts"][0]


SILVER_CONTROLS = {
    "span_moved": lambda r: first_fact(r).update(byte_start=first_fact(r)["byte_start"] + 1,
                                                 quote=first_fact(r)["quote"][1:]),
    "value_changed": lambda r: first_fact(r).update(value="incompatible"),
    "predicate_changed": lambda r: first_fact(r).update(predicate="dechallenge", value="positive"),
    "fact_dropped": lambda r: r["facts"].pop(),
    "fact_added_not_pointed_at": lambda r: r["facts"].append(dict(first_fact(r), id="f9", byte_start=0, byte_end=9,
                                                                  quote=r["text"][:9])),
    "table_answer_changed": lambda r: r["meta"]["item_answers"]["3"].update(answer="no"),
    "split_moved": lambda r: r.update(split="train" if r["split"] != "train" else "test"),
    "id_changed": lambda r: r.update(id="silver-PMC124"),
    "output_sha256_changed": lambda r: r["provenance"]["llm"].update(output_sha256="0" * 64),
    "extra_provenance_key": lambda r: r["provenance"].update(note="x"),
    "date_after_cutoff": lambda r: r["provenance"].update(firstPublicationDate="2026-07-01"),
    "doi_changed": lambda r: r["provenance"].update(doi="10.1/y"),
    "quote_counts_changed": lambda r: r["meta"]["quotes"].update(accepted=99),
}


@pytest.mark.parametrize("name", sorted(SILVER_CONTROLS))
def test_silver_negative_controls(silver, name):
    r, d, _, _ = silver
    p, _ = check(mut(r, SILVER_CONTROLS[name]))
    assert p, name


def test_silver_benchmark_pmcid_and_doi_fail(silver, monkeypatch):
    r, _, _, _ = silver
    monkeypatch.setattr(V, "benchmark_keys", lambda: ({"PMC123"}, set()))
    assert "silver_pmcid_is_a_benchmark_case" in check(r)[0]
    monkeypatch.setattr(V, "benchmark_keys", lambda: (set(), {"10.1/x"}))
    assert "silver_doi_is_a_benchmark_case" in check(r)[0]


def test_silver_model_output_must_be_the_pinned_one(silver):
    r, _, lines, _ = silver
    lines["PMC123"] = dict(lines["PMC123"], raw=lines["PMC123"]["raw"].replace("[]", '["x"]', 1))
    assert "silver_model_output_sha256" in check(r)[0]
    del lines["PMC123"]
    assert "silver_no_model_output_for_pmcid" in check(r)[0]


def test_silver_record_relabelled_or_marked_on_another_tier_fails(silver):
    r, _, _, _ = silver
    assert "silver_markers_on_a_non_silver_tier" in check(mut(r, lambda x: x.update(tier="real_naranjo")))[0]
    assert "silver_markers_on_a_non_silver_tier" in check(mut(r, lambda x: x.update(tier="template")))[0]
    real, _ = TE.run(article())
    assert "silver_markers_on_a_non_silver_tier" in V.check_record(
        mut(real, lambda x: x["provenance"].update(llm={})), None)[0]


def test_silver_source_tamper_fails(silver):
    r, d, _, _ = silver
    xml = (d / "PMC123.xml").read_bytes()
    (d / "PMC123.xml").write_bytes(xml.replace(b"generalized rash", b"localized rash"))
    assert check(r, d)[0]
    (d / "PMC123.xml").write_bytes(xml.replace(b"/by/4.0/", b"/by-nc/4.0/"))
    assert check(r, d)[0]
    (d / "PMC123.xml").write_bytes(b'<!DOCTYPE a [<!ENTITY x "y">]>' + xml)
    assert "entity_declaration" in check(r, d)[0]
    (d / "PMC123.xml").write_bytes(xml)
    assert check(r, d) == ([], False)


def test_silver_prompt_change_after_the_run_fails(silver, monkeypatch):
    r, _, _, _ = silver
    real = B.prompt_bundle()
    monkeypatch.setattr(B, "prompt_bundle", lambda prompt_dir=None: dict(real, bundle="f" * 64))
    assert any(p.startswith("silver_model_output_not_bound") for p in check(r)[0])


def test_silver_unknown_to_stats_fails(silver):
    r, _, _, st = silver
    st["ids"].clear()
    assert "silver_pmcid_not_in_stats" in check(r)[0]


def test_silver_record_file_and_cli_flag(silver, tmp_path):
    r, _, _, _ = silver
    assert V.file_problems(r, str(tmp_path / "real_silver.jsonl.gz")) == []
    assert V.file_problems(r, str(tmp_path / "real_naranjo.jsonl.gz")) == ["record_not_in_its_tiers_file"]


def test_silver_record_dumps_round_trip(silver):
    r, _, _, _ = silver
    assert json.loads(dumps(r)) == r


# ----------------------------------------------------------------------------------------------- the benchmark wall
BENCH_XML = TE.doc([], extra=" " + " ".join(f"Sentence number {i} of the benchmark case about drug {i} and event {i}."
                                            for i in range(40))).replace(b"A case", b"A benchmark case report")


OTHER_BENCH_XML = TE.doc([], extra=" " + " ".join(f"Zebra line {i} quartz {i} violet {i} lantern {i}."
                                                  for i in range(40))).replace(b"A case", b"A second benchmark report")


def wall_cache():
    return {"PMC500.xml": OTHER_BENCH_XML,
            "PMC501.xml": BENCH_XML.replace(b"<article-meta>", b'<article-meta><article-id pub-id-type="doi">10.5/D'
                                                               b'EF</article-id>')}


def wall(extra_names=(), cache=None):
    manifest = json.dumps({"cases": [{"pmcid": "PMC500", "doi": "10.5/ABC", "ground_truth": "never read"}]}).encode()
    cache = wall_cache() if cache is None else cache
    return L.BenchmarkWall.from_sources(manifest, list(cache) + list(extra_names), cache.__getitem__)


def test_wall_pmcid_doi_title_and_near_duplicate():
    w = wall()
    assert w.reason("PMC500", None, None, None) == "benchmark_pmcid"       # manifest
    assert w.reason("PMC501", None, None, None) == "benchmark_pmcid"       # cache file name
    assert w.reason("PMC9", "https://doi.org/10.5/abc", None, None) == "benchmark_doi"
    assert w.reason("PMC9", "10.5/def", None, None) == "benchmark_doi"     # DOI read from the cache XML
    assert w.reason("PMC9", None, "A Benchmark Case Report!", None) == "benchmark_title"
    near = B.silver_text(BENCH_XML).replace("Sentence number 3 ", "Sentence no 3 ")
    assert w.reason("PMC9", None, "other", near) == "benchmark_near_duplicate"
    assert w.reason("PMC9", "10.9/z", "another title", NARRATIVE) is None
    assert w.max_overlap(NARRATIVE) < L.NEAR_DUP_FRACTION


def test_wall_fingerprint_holds_hashes_not_values():
    fp = wall().fingerprint()
    blob = json.dumps(fp)
    assert "PMC500" not in blob and "10.5" not in blob and "benchmark case" not in blob
    assert fp["n_pmcids"] == 2 and fp["n_texts"] == 2 and fp["unreadable"] == 0


def test_wall_fails_closed_on_a_missing_partial_or_unreadable_cache(tmp_path):
    # a benchmark case with no cache XML: the title and near-duplicate tests would compare against nothing
    partial = {k: v for k, v in wall_cache().items() if k != "PMC500.xml"}
    with pytest.raises(ValueError, match="wall incomplete"):
        wall(cache=partial)
    with pytest.raises(ValueError, match="wall incomplete"):
        wall(cache={})
    # an unreadable cache file is refused, not skipped
    bad = dict(wall_cache(), **{"PMC502.xml": b'<!DOCTYPE x [<!ENTITY a "b">]><x/>'})
    with pytest.raises(ValueError, match="wall incomplete"):
        wall(cache=bad)
    # a cache XML without a title or DOI is still shingled (near-duplicate test does not depend on metadata)
    bare = BENCH_XML.replace(b"<article-title>", b"<x>").replace(b"</article-title>", b"</x>")
    w = wall(cache=dict(wall_cache(), **{"PMC501.xml": bare}))
    near = B.silver_text(BENCH_XML).replace("Sentence number 3 ", "Sentence no 3 ")
    assert w.reason("PMC9", None, "other", near) == "benchmark_near_duplicate"
    # a mistyped cache directory is an error, not an empty cache
    with pytest.raises(FileNotFoundError):
        L.dir_reader(tmp_path / "no-such-dir")
    (tmp_path / "PMC500.xml").write_bytes(OTHER_BENCH_XML)
    names, read = L.dir_reader(tmp_path)
    assert names == ["PMC500.xml"] and read("PMC500.xml") == OTHER_BENCH_XML


def test_verifier_requires_a_complete_wall_in_the_stats():
    keys = ({"PMC500"}, set())
    good = {"wall": {"n_texts": 2, "n_pmcids": 2, "unreadable": 0}}
    assert V.silver_wall_complete(good, keys)
    for w in ({"n_texts": 1, "n_pmcids": 2, "unreadable": 0},       # a benchmark PMCID without a shingled text
              {"n_texts": 2, "n_pmcids": 2, "unreadable": 1},       # an unreadable cache file
              {"n_texts": 0, "n_pmcids": 0, "unreadable": 0},       # fewer excluded PMCIDs than benchmark cases
              {"n_texts": True, "n_pmcids": True, "unreadable": 0},  # booleans are not counts
              None):
        assert not V.silver_wall_complete({"wall": w}, keys)
    assert not V.silver_wall_complete(good, None)


def test_wall_refuses_odd_cache_names_and_bad_manifests():
    with pytest.raises(ValueError):
        wall(extra_names=["../x.xml"])
    with pytest.raises(ValueError):
        L.manifest_keys(json.dumps({"cases": [{"pmcid": "../etc"}]}).encode())
    with pytest.raises(ValueError):
        L.manifest_keys(json.dumps({"cases": []}).encode())


def test_wall_reads_only_pmcid_and_doi_from_the_manifest():
    pm, dois = L.manifest_keys(json.dumps({"cases": [{"pmcid": "PMC1", "doi": "10.1/A", "presentation": {"x": 1}}]}).encode())
    assert pm == {"PMC1"} and dois == {"10.1/a"}


def test_the_committed_benchmark_manifest_is_walled():
    keys = L.manifest_keys(V.BENCHMARK_MANIFEST.read_bytes())
    assert len(keys[0]) == 165
