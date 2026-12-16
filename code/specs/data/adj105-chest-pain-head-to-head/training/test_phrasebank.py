"""test_phrasebank.py -- the owner's rule, checked: no Claude-written sentence or phrase in training text.

THE RULE (repo owner, 2026-12-16): every sentence or phrase in training data comes from licensed
real text, a permissive open-weights model run locally, or the owner.  These tests check, with no
model and no network:

1. every bank row names a real source (PMCID, DOI, CC BY / CC BY-SA licence, sentence sha256) and
   none comes from a benchmark or real-tier document;
2. both mining classifiers, re-run now, agree with every stored row;
3. every byte of every template record is a mined unit or listed glue (with negative controls
   for the scanner);
4. none of the retired phase-1 phrasings (a test fixture, not training data) is back;
5. the miner refuses hostile XML and non-CC-BY licences (negative controls).

Set ``ADJ105_XML_DIR`` to the cached pool XML to also re-mine and compare byte-for-byte
(reported as SKIPPED otherwise, never as passed).
"""

from __future__ import annotations

import copy
import gzip
import hashlib
import json
import os
import re
from pathlib import Path

import pytest

import synth
import templates
from phrasebank import concepts, cues, make_exclusions, mine
from phrasebank.bank import FILES, Bank
from render import replay_edits
from verify_dataset import scan_template_record

HERE = Path(__file__).resolve().parent
DATA = HERE / "data"
BANK = Bank.load()
STATS = json.loads((DATA / "phrasebank" / "stats.json").read_text())
FIXTURE = json.loads((HERE / "test_fixtures" / "retired_phase1_phrasings.json").read_text())
XML = Path(os.environ["ADJ105_XML_DIR"]) if os.environ.get("ADJ105_XML_DIR") else None


def read_gz(path: Path) -> list[dict]:
    with gzip.open(path, "rt", encoding="utf-8") as fh:
        return [json.loads(line) for line in fh]


TEMPLATES = read_gz(DATA / "templates.jsonl.gz")
SENTENCE_ROWS = BANK.facts + BANK.traps + BANK.distractors


# ---- 1. provenance of every bank row -----------------------------------------------------------
def test_every_sentence_row_has_complete_provenance():
    for r in SENTENCE_ROWS:
        src = r["source"]
        assert re.fullmatch(r"PMC[0-9]{1,10}", src["pmcid"]), r["id"]
        assert src["licence"] in ("cc by", "cc by-sa"), r["id"]
        assert src["doi"] is None or src["doi"].startswith("10."), r["id"]  # some pool articles have no DOI
        assert type(src["byte_start"]) is int and type(src["byte_end"]) is int and 0 <= src["byte_start"] < src["byte_end"]
        original = r.get("original", r["text"])
        assert hashlib.sha256(original.encode("utf-8")).hexdigest() == src["sentence_sha256"], r["id"]
        assert len(original.encode("utf-8")) == src["byte_end"] - src["byte_start"], r["id"]
        if "deleted" in r:  # the only edit the miner makes: delete figure/table pointers
            kept, pos = [], 0
            for a, b in r["deleted"]:
                assert mine.POINTER.fullmatch(original[a:b]), (r["id"], original[a:b])
                kept.append(original[pos:a])
                pos = b
            assert "".join(kept) + original[pos:] == r["text"], r["id"]
        else:
            assert r["text"] == original


def test_headers_and_abbreviations_are_attested_in_several_documents():
    for h in BANK.headers:
        assert h["n_docs"] >= mine.MIN_HEADER_DOCS and cues.section_ok("## " + h["text"])
    for a in BANK.abbreviations:
        assert a["n_docs"] >= mine.MIN_ABBR_DOCS and all(re.fullmatch(r"PMC[0-9]{1,10}", p) for p in a["pmcids"])


def test_no_benchmark_or_real_tier_document_was_mined():
    ex = json.loads((HERE / "phrasebank" / "exclusions.json").read_text())
    banned = set(ex["pmcids"]["benchmark"]) | set(ex["pmcids"]["real_tier"])
    assert len(ex["pmcids"]["benchmark"]) >= 97 and len(ex["pmcids"]["real_tier"]) == 16
    used = {r["source"]["pmcid"] for r in SENTENCE_ROWS} | {p for r in BANK.headers + BANK.abbreviations for p in r["pmcids"]}
    assert not used & banned
    assert STATS["log"]["doc_refused:excluded_real_tier"] == 16
    pool = json.loads((HERE.parent / "TRAIN_POOL.json").read_text())["records"]
    assert all(r["first_publication_date"] < ex["cutoff_first_publication_date"] for r in pool if r["pmcid"] in used)


def test_exclusions_file_is_what_make_exclusions_produces(capsys):
    make_exclusions.main()
    assert json.loads(capsys.readouterr().out) == json.loads((HERE / "phrasebank" / "exclusions.json").read_text())


def test_bank_file_hashes_match_stats():
    for name in FILES.values():
        with gzip.open(DATA / "phrasebank" / name, "rb") as fh:
            assert hashlib.sha256(fh.read()).hexdigest() == STATS["files_sha256_uncompressed"][name], name


# ---- 2. the two classifiers agree with every stored row ---------------------------------------
def test_both_classifiers_reproduce_every_fact_row():
    for r in BANK.facts:
        a = cues.classify(r["text"])
        assert a.reject is None, (r["id"], a.reject)
        got = sorted((f.predicate, f.polarity, f.start, f.end) for f in a.facts)
        assert got == sorted((f["predicate"], f["polarity"], f["start"], f["end"]) for f in r["facts"]), r["id"]
        mapped = {(f["predicate"], f["polarity"]) for f in r["facts"] if f["predicate"] != "unmapped"}
        assert concepts.predicates(r["text"]) == mapped, r["id"]


def test_traps_and_distractors_carry_no_fact_for_either_classifier():
    for r in BANK.traps + BANK.distractors:
        a = cues.classify(r["text"])
        assert a.reject is None and not a.facts and a.trap == (r["kind"] == "trap"), r["id"]
        assert concepts.predicates(r["text"]) == set(), r["id"]


@pytest.mark.parametrize(("sentence", "expect"), [
    # (negative controls: test inputs, not training text)
    ("He denied nausea and diaphoresis.", {("associated_symptom(nausea_vomiting)", "negated"),
                                           ("associated_symptom(diaphoresis)", "negated")}),
    ("ECG showed ST elevation in leads V1-V3.", {("ecg(new_st_elevation)", "present")}),
    ("The ECG showed no acute ST changes.", {("denied(ecg_acute_st_changes)", "present")}),
    ("Her heart rate was 124 beats per minute.", {("vital_signs(tachycardia)", "present")}),
    ("Her heart rate was 84 beats per minute.", set()),
])
def test_classifiers_on_small_cases(sentence, expect):
    a = cues.classify(sentence)
    assert a.reject is None
    assert {(f.predicate, f.polarity) for f in a.facts if f.predicate != "unmapped"} == expect
    assert concepts.predicates(sentence) == expect


@pytest.mark.parametrize("sentence", [
    "Nasogastric tube placement was deferred due to lack of vomiting.",  # a negation word A has no scope for
    "Patients with diabetes often present atypically.",  # generic, not this patient
    "The ECG showed acute inferior STEMI.",  # names the diagnosis
    "Her only drug allergy was codeine, which caused dyspnea.",  # a symptom that is not the presentation
])
def test_miner_refuses(sentence):
    assert mine.judge(sentence)[0] == "refused"


def test_negation_scope_stops_at_a_new_clause():
    s = "There was no significant association with exertion, and there were no relieving factors."
    a = cues.classify(s)
    assert a.reject is None
    assert all("and there" not in s[f.start:f.end] for f in a.facts)
    assert ("precipitator(exertional)", "negated") in {(f.predicate, f.polarity) for f in a.facts}


def test_thin_and_uncovered_cells_are_reported_not_filled():
    cov = mine.coverage(BANK.facts, synth.PREDICATES)
    assert cov == STATS["coverage"]
    counts = BANK.cell_counts()
    for cell in cov["uncovered"]:
        p, pol = cell.split("|")
        assert counts.get((p, pol), 0) == 0
        assert not any(f["predicate"] == p and f["polarity"] == pol for r in TEMPLATES for f in r["facts"])


# ---- 3. provenance scan over the generated tier -----------------------------------------------
def test_every_template_record_is_attributed_byte_for_byte():
    assert len(TEMPLATES) == 3000
    problems = [(r["id"], p) for r in TEMPLATES for p in scan_template_record(r, BANK)]
    assert not problems, problems[:10]
    glue = {g[2] for r in TEMPLATES for g in r["provenance"]["glue"]}
    assert glue <= {" ", "\n"}


def test_glue_list_is_whitespace_and_a_full_stop_only():
    assert all(re.fullmatch(r"[ \n.]", g) for g in templates.GLUE_STRINGS)
    assert not any(hasattr(templates, name) for name in ("PRESENT", "NEGATED", "FILLER", "UNMAPPED_PRESENT", "ITEM_PMH"))


def test_scanner_negative_controls():
    r = next(x for x in TEMPLATES if not any(u["flags"].get("edits") for u in x["provenance"]["units"]) and x["facts"])
    assert scan_template_record(r, BANK) == []
    stray = copy.deepcopy(r)
    stray["text"] += " Plus a sentence nobody mined."
    assert "unattributed_bytes" in scan_template_record(stray, BANK)
    g = copy.deepcopy(r)
    if g["provenance"]["glue"]:
        g["provenance"]["glue"][0][2] = "; "
        assert any(p.startswith("glue_not_listed") for p in scan_template_record(g, BANK))
    unknown = copy.deepcopy(r)
    unknown["provenance"]["units"][0]["bank_id"] = "fs-000000000000"
    assert any(p.startswith("unit_not_in_bank") for p in scan_template_record(unknown, BANK))
    changed = copy.deepcopy(r)
    u = changed["provenance"]["units"][0]
    changed["text"] = changed["text"][:u["byte_start"]] + "Q" + changed["text"][u["byte_start"] + 1:]
    assert any(p.startswith("unit_text_differs") for p in scan_template_record(changed, BANK))
    flipped = copy.deepcopy(r)
    f0 = flipped["facts"][0]
    f0["polarity"] = "negated" if f0["polarity"] == "present" else "present"
    assert any(p.startswith("fact_label_differs") for p in scan_template_record(flipped, BANK))
    forged = copy.deepcopy(r)
    forged["provenance"]["units"][0]["flags"]["edits"] = [{"op": "typo", "at": 0, "before": "zzz", "after": "y"}]
    assert any(p.startswith("edit_does_not_replay") for p in scan_template_record(forged, BANK))


def test_logged_edits_replay_exactly():
    n = 0
    for r in TEMPLATES:
        raw = r["text"].encode("utf-8")
        for u in r["provenance"]["units"]:
            if u["flags"].get("edits"):
                n += 1
                want = replay_edits(BANK.by_id[u["bank_id"]]["text"], u["flags"]["edits"])
                assert raw[u["byte_start"]:u["byte_end"]] == want.encode("utf-8")
    assert n > 100


# ---- 4. the retired phase-1 phrasings are gone ------------------------------------------------
_MARK = re.compile(r"\[\[(?:\d+\|)?(.+?)\]\]")
_SLOT = re.compile(r"\{[A-Za-z_0-9]+\}")


def _whole_phrasing_regex(p: str) -> re.Pattern:
    body = _MARK.sub(lambda m: m.group(1), p).strip()
    parts = [re.escape(x) for x in _SLOT.split(body)]
    return re.compile(r"\S{1,30}".join(parts).rstrip("\\.") + r"\.?", re.I)


def _words(p: str) -> int:
    return len(_SLOT.sub("", _MARK.sub(lambda m: m.group(1), p)).split())


def test_no_retired_phrasing_survives_in_generated_text():
    """(a) no generated sentence or heading *is* a retired phrasing (slots as wildcards); (b) the retired
    openers and filler sentences occur nowhere; (c) the retired layout headings start no line."""
    blob = "\n".join(r["text"] for r in TEMPLATES)
    units = set()
    for r in TEMPLATES:
        raw = r["text"].encode("utf-8")
        units |= {raw[u["byte_start"]:u["byte_end"]].decode("utf-8") for u in r["provenance"]["units"]}
    found = []
    for group, phrasings in FIXTURE["phrasings"].items():
        if group == "synth._layout":
            found += [(group, lit) for lit in phrasings if lit.strip() and re.search(r"(?m)^" + re.escape(lit.strip()), blob)]
            continue
        for p in phrasings:
            rx = _whole_phrasing_regex(p)
            if group in ("synth.OPENERS", "synth.BARE_OPENERS", "templates.FILLER") and _words(p) >= 3 and rx.search(blob):
                found.append((group, p))
            found += [(group, p, u) for u in units if rx.fullmatch(u)]
    assert not found, found[:10]


def test_retired_phrasing_detector_negative_control():
    p = FIXTURE["phrasings"]["templates.NEGATED"][0]
    sentence = _SLOT.sub("He", _MARK.sub(lambda m: m.group(1), p)).strip()
    assert _whole_phrasing_regex(p).fullmatch(sentence)


def test_retired_phrase_fragments_found_in_generated_text_all_come_from_real_sentences():
    """Shorter fragments (4+ words) of retired phrasings do occur -- "vital signs within normal limits"
    is ordinary clinical English.  Every such occurrence must sit inside a mined unit whose bank
    sentence contains it, i.e. it came from a real article, not from a generator table."""
    frags = set()
    for group, phrasings in FIXTURE["phrasings"].items():
        if group == "synth._layout":
            continue
        for p in phrasings:
            for frag in _SLOT.split(_MARK.sub(lambda m: m.group(1), p)):
                frag = re.sub(r"\s+", " ", frag).strip(" ,;.-")
                if len(frag.split()) >= 4:
                    frags.add(frag.lower())
    for r in TEMPLATES:
        low = r["text"].lower()
        raw = r["text"].encode("utf-8")
        for frag in frags:
            for m in re.finditer(re.escape(frag), low):
                bs = len(r["text"][:m.start()].encode("utf-8"))
                unit = next(u for u in r["provenance"]["units"] if u["byte_start"] <= bs < u["byte_end"])
                assert frag in BANK.by_id[unit["bank_id"]]["text"].lower() or \
                    frag in raw[unit["byte_start"]:unit["byte_end"]].decode().lower(), (r["id"], frag)


def test_fixture_is_marked_as_not_training_data():
    assert FIXTURE["_note"].startswith("TEST FIXTURE, NOT TRAINING DATA")
    assert sum(len(v) for v in FIXTURE["phrasings"].values()) > 250
    src = (HERE / "synth.py").read_text()
    for lit in ("TRIAGE NOTE", "PHYSICIAN NOTE", "presenting to the ED", "Chief complaint"):
        assert lit not in src


# ---- 5. the miner's input guards ---------------------------------------------------------------
@pytest.mark.parametrize(("blob", "reason"), [
    (b"\xff\xfe<\x00a\x00/\x00>\x00", "wide_encoding_bom"),
    (b"<a>\x00</a>", "nul_byte"),
    (b"hello <a/>", "not_ascii_compatible_start"),
    (b'<!DOCTYPE a [<!ENTITY x "y">]><a>&x;</a>', "entity_declaration"),
    (b"<?xml version='1.0'?><a/>", None),
])
def test_xml_guard(blob, reason):
    assert mine.xml_reject_reason(blob) == reason


@pytest.mark.parametrize(("lic", "ok"), [
    ("http://creativecommons.org/licenses/by/4.0/", True),
    ("https://creativecommons.org/licenses/by-sa/4.0/", True),
    ("https://creativecommons.org/licenses/by-nc/4.0/", False),
    ("https://creativecommons.org/licenses/by-nc-nd/4.0/", False),
    ("This is an open access article under the Creative Commons Attribution License.", True),
    ("Creative Commons Attribution-NonCommercial License", False),
    ("", False),
])
def test_licence_gate(lic, ok):
    assert mine.licence_ok(lic) is ok


def _pool_record(pm: str, xml: bytes, **kw) -> dict:
    return {"pmcid": pm, "doi": "10.0/x", "first_publication_date": "2024-01-01", "license": "cc by",
            "xml_sha256": hashlib.sha256(xml).hexdigest(), **kw}


def test_document_gate_negative_controls(tmp_path):
    lic = b'<license xlink:href="http://creativecommons.org/licenses/by/4.0/" xmlns:xlink="http://www.w3.org/1999/xlink"/>'
    good = b'<article xmlns:xlink="http://www.w3.org/1999/xlink"><front>' + lic + b"</front><body><p>x</p></body></article>"
    nc = good.replace(b"licenses/by/", b"licenses/by-nc/")
    ent = b'<!DOCTYPE a [<!ENTITY x "y">]>' + good
    (tmp_path / "PMC1.xml").write_bytes(good)
    (tmp_path / "PMC2.xml").write_bytes(nc)
    (tmp_path / "PMC3.xml").write_bytes(ent)
    (tmp_path / "PMC4.xml").write_bytes(good)
    (tmp_path / "PMC5.xml").write_bytes(good)
    pool = [_pool_record("PMC1", good), _pool_record("PMC2", nc), _pool_record("PMC3", ent),
            _pool_record("PMC4", b"other bytes"), _pool_record("PMC5", good, first_publication_date="2026-07-01"),
            _pool_record("../PMC6", good), _pool_record("PMC7", good, license="cc by-nc")]
    excl = {"cutoff": "2026-07-01", "ids": {"benchmark": {"PMC8"}}}
    pool.append(_pool_record("PMC8", good))
    log: dict = __import__("collections").Counter()
    docs = list(mine.iter_docs(pool, tmp_path, excl, log))
    assert [d.pmcid for d in docs] == ["PMC1"]
    assert log["doc_refused:article_licence_not_cc_by_or_by_sa"] == 1
    assert log["doc_refused:entity_declaration"] == 1
    assert log["doc_refused:xml_sha256_differs_from_pool"] == 1
    assert log["doc_refused:published_on_or_after_cutoff_or_undated"] == 1
    assert log["doc_refused:bad_pmcid"] == 1
    assert log["doc_refused:pool_licence_not_cc_by_or_by_sa"] == 1
    assert log["doc_refused:excluded_benchmark"] == 1


def test_clean_gate_and_pointer_deletion():
    s, cut = mine.strip_pointers("An ECG showed ST elevation in leads V1-V3 (Figure ).")
    assert s == "An ECG showed ST elevation in leads V1-V3." and cut == [[41, 51]]
    assert mine.clean_reason("He was seen in 2019 with chest pain.") == "year"
    assert mine.clean_reason("He and she were seen with chest pain today.") == "both_genders"
    assert mine.clean_reason("as shown in the table above.") is not None


@pytest.mark.skipif(XML is None, reason="set ADJ105_XML_DIR to the cached pool XML to re-mine")
def test_re_mining_reproduces_the_committed_banks(tmp_path):
    pool = json.loads((HERE.parent / "TRAIN_POOL.json").read_text())["records"]
    ids = {r["pmcid"] for r in pool}
    extra = sorted(p.name for p in XML.glob("*.xml") if p.stem not in ids)
    banks, _ = mine.mine(pool, XML, mine.load_exclusions(HERE / "phrasebank" / "exclusions.json"), extra)
    for kind, rows in banks.items():
        sha = mine.write_jsonl_gz(tmp_path / mine.FILES[kind], rows)
        assert sha == STATS["files_sha256_uncompressed"][mine.FILES[kind]], kind
