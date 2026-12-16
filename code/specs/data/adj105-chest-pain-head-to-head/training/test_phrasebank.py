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
5. the miner refuses hostile XML and non-CC-BY licences (negative controls);
6. the security review's proofs of concept (a forged edit that swaps a mined sentence for prose, a
   tier flip, a dropped label, ...) now fail verification and assembly.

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
from noise import MAX_EDITS_PER_UNIT, edit_problem, typo_outputs
from phrasebank import concepts, cues, make_exclusions, mine
from phrasebank.bank import FILES, Bank
from render import replay_edits
from verify_dataset import check_record, scan_template_record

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
    next(u for u in forged["provenance"]["units"] if u["kind"] != "header")["flags"]["edits"] = [
        {"op": "typo", "at": 0, "before": "zzz", "after": "y"}]
    assert any(p.startswith("edit_rejected:edit_does_not_apply") for p in scan_template_record(forged, BANK))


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
    try:
        canonical = hashlib.sha256(mine.canon.canonicalize(xml).encode("utf-8")).hexdigest()
    except Exception:  # noqa: BLE001 -- a record for bytes that do not parse still needs some hash
        canonical = "0" * 64
    return {"pmcid": pm, "doi": "10.0/x", "first_publication_date": "2024-01-01", "license": "cc by",
            "xml_sha256": hashlib.sha256(xml).hexdigest(), "canonical_text_sha256": canonical, **kw}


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


def test_clean_gate_tests_the_first_word_and_dates(monkeypatch):
    """Security review: the first word used to be exempt from the proper-noun test."""
    common = {"the": 50, "patient": 50, "presented": 50, "with": 50, "chest": 50, "pain": 50, "general": 50,
              "hospital": 50, "at": 50, "on": 50, "additionally": 1, "she": 50, "was": 50, "seen": 50}
    monkeypatch.setattr(mine, "LOWER_DOCS", __import__("collections").Counter(common))
    monkeypatch.setattr(mine, "INITIAL_DOCS", __import__("collections").Counter({"Additionally": 9, "The": 50}))
    assert mine.clean_reason("The patient presented with chest pain.") is None  # control
    assert mine.clean_reason("John presented with chest pain.") == "proper_noun"
    assert mine.clean_reason("Massachusetts General Hospital saw the patient.") == "proper_noun"
    # a sentence-initial word many documents open a sentence with is not a name
    assert mine.clean_reason("Additionally, the patient presented with chest pain.") is None
    assert mine.clean_reason("On March 3 she was seen with chest pain.") == "date"
    assert mine.clean_reason("She was seen on the 3rd of March with chest pain.") == "date"


@pytest.mark.parametrize(("lic", "ok"), [
    ("Creative Commons Attribution\u2011NonCommercial 4.0 License", False),  # non-breaking hyphen
    ("Creative Commons Attribution Non\u2010Commercial License", False),  # Unicode hyphen inside the word
    ("Creative Commons Attribution No\u2013Derivatives License", False),  # en dash
])
def test_licence_gate_reads_unicode_hyphens(lic, ok):
    assert mine.licence_ok(lic) is ok


def test_article_licence_is_read_from_the_tree():
    xml = (b'<article xmlns:xlink="http://www.w3.org/1999/xlink"><front><license '
           b'xlink:href="http://creativecommons.org/licenses/by/4.0/"><p>Some text, NonCommercial.</p></license>'
           b"</front></article>")
    lic = mine.article_licence(mine.ET.fromstring(xml))
    assert "licenses/by/4.0" in lic and "NonCommercial" in lic and not mine.licence_ok(lic)
    # many <license> elements: linear in the tree, no regex backtracking over the raw bytes
    many = b"<article>" + b"<license>x</license>" * 20000 + b"</article>"
    assert mine.article_licence(mine.ET.fromstring(many)).count("x") == 20000


def test_document_gate_parse_errors_and_missing_pool_hashes(tmp_path):
    lic = b'<license xlink:href="http://creativecommons.org/licenses/by/4.0/" xmlns:xlink="http://www.w3.org/1999/xlink"/>'
    good = b'<article xmlns:xlink="http://www.w3.org/1999/xlink"><front>' + lic + b"</front><body><p>x</p></body></article>"
    broken = b"<article><front>" + b"<license " * 50000  # unclosed tags: a parse error, skipped, counted
    (tmp_path / "PMC1.xml").write_bytes(good)
    (tmp_path / "PMC2.xml").write_bytes(broken)
    (tmp_path / "PMC3.xml").write_bytes(good)
    (tmp_path / "PMC4.xml").write_bytes(good)
    no_xml_hash = _pool_record("PMC3", good)
    del no_xml_hash["xml_sha256"]
    no_canon_hash = _pool_record("PMC4", good)
    del no_canon_hash["canonical_text_sha256"]
    pool = [_pool_record("PMC1", good), _pool_record("PMC2", broken), no_xml_hash, no_canon_hash]
    log: dict = __import__("collections").Counter()
    docs = list(mine.iter_docs(pool, tmp_path, {"cutoff": "2026-07-01", "ids": {}}, log))
    assert [d.pmcid for d in docs] == ["PMC1"]
    assert log["doc_refused:xml_parse_error"] == 1
    assert log["doc_refused:pool_record_without_hashes"] == 2


# ---- 6. the security review's proofs of concept, as negative controls ------------------------------
def _clean_template() -> dict:
    return next(r for r in TEMPLATES if not check_record(r, None, BANK)[0] and len(r["facts"]) >= 2
                and any(not u["facts"] for u in r["provenance"]["units"]))


def _replace_unit_text(r: dict, u: dict, new: str) -> None:
    """Swap the bytes of unit ``u`` for ``new`` and shift every later offset, as a forger would."""
    raw = r["text"].encode("utf-8")
    bs, be = u["byte_start"], u["byte_end"]
    delta = len(new.encode("utf-8")) - (be - bs)
    r["text"] = (raw[:bs] + new.encode("utf-8") + raw[be:]).decode("utf-8")
    r["text_sha256"] = hashlib.sha256(r["text"].encode("utf-8")).hexdigest()
    u["byte_end"] = be + delta
    for x in r["provenance"]["units"]:
        if x is not u and x["byte_start"] >= be:
            x["byte_start"] += delta
            x["byte_end"] += delta
    for g in r["provenance"]["glue"]:
        if g[0] >= be:
            g[0] += delta
            g[1] += delta
    for f in r["facts"]:
        if f["byte_start"] >= be:
            f["byte_start"] += delta
            f["byte_end"] += delta


def test_poc_forged_edit_cannot_swap_a_mined_sentence_for_prose():
    """poc.py (HIGH): a logged 'typo' whose before is a whole sentence and whose after is any prose
    used to replay, so the scan accepted arbitrary text."""
    r = copy.deepcopy(_clean_template())
    u = next(u for u in r["provenance"]["units"] if not u["facts"])
    old = r["text"].encode("utf-8")[u["byte_start"]:u["byte_end"]].decode("utf-8")
    new = "THIS SENTENCE WAS NOT MINED."
    u["flags"]["edits"] = list(u["flags"].get("edits", [])) + [{"op": "typo", "at": 0, "before": old, "after": new}]
    _replace_unit_text(r, u, new)
    problems, _ = check_record(r, None, BANK)
    assert any(p.startswith("edit_rejected:typo_not_a_single_slip") for p in problems), problems


def test_poc_tier_flip_fails_closed():
    """poc.py (MEDIUM): a record re-labelled as tier 'paraphrase' used to skip the attribution scan."""
    r = copy.deepcopy(_clean_template())
    r["tier"], r["id"], r["provenance"] = "paraphrase", "synth-p-x", {"kind": "synthetic"}
    problems, _ = check_record(r, None, BANK)
    assert "tier_not_allowed:'paraphrase'" in problems and "template_without_unit_provenance" in problems
    r2 = copy.deepcopy(_clean_template())
    r2["tier"], r2["id"] = None, "anything"  # no tier at all: still scanned, still fails
    assert any(p.startswith("tier_not_allowed") for p in check_record(r2, None, BANK)[0])


def test_poc_dropped_label_is_caught():
    """poc2.py (LOW): deleting every label of one unit (the text still states the fact) used to pass."""
    r = copy.deepcopy(_clean_template())
    u = next(u for u in r["provenance"]["units"] if u["facts"])
    drop = {fi for fi, _ in u["facts"]}
    keep = [i for i in range(len(r["facts"])) if i not in drop]
    remap = {o: n for n, o in enumerate(keep)}
    r["facts"] = [r["facts"][i] for i in keep]
    u["facts"] = []
    for x in r["provenance"]["units"]:
        x["facts"] = [[remap[fi], bj] for fi, bj in x["facts"]]
    problems, _ = check_record(r, None, BANK)
    assert any(p.startswith("unit_labels_differ_from_bank_facts") for p in problems), problems


def test_distractor_and_header_units_cannot_carry_labels():
    r = copy.deepcopy(_clean_template())
    u = next(u for u in r["provenance"]["units"] if not u["facts"])
    f = copy.deepcopy(r["facts"][0])
    raw = r["text"].encode("utf-8")
    f["byte_start"], f["byte_end"] = u["byte_start"], u["byte_end"]
    f["quote"] = raw[u["byte_start"]:u["byte_end"]].decode("utf-8")
    r["facts"].append(f)
    u["facts"] = [[len(r["facts"]) - 1, 0]]
    assert any(p.startswith("unit_labels_differ_from_bank_facts") for p in check_record(r, None, BANK)[0])
    kind = copy.deepcopy(_clean_template())
    v = next(u for u in kind["provenance"]["units"] if u["facts"])
    v["kind"] = "distractor"
    assert any(p.startswith("unit_kind_differs_from_bank") for p in check_record(kind, None, BANK)[0])


def test_edited_fact_span_must_be_the_bank_span_carried_through_the_edits():
    r = next(x for x in TEMPLATES if any(u["flags"].get("edits") and u["facts"] for u in x["provenance"]["units"]))
    assert scan_template_record(r, BANK) == []
    r = copy.deepcopy(r)
    u = next(u for u in r["provenance"]["units"] if u["flags"].get("edits") and u["facts"])
    fi = u["facts"][0][0]
    f = r["facts"][fi]
    # shrink the span by its last byte: still inside the unit, still a verbatim quote, but not the bank's span
    f["byte_end"] -= 1
    f["quote"] = r["text"].encode("utf-8")[f["byte_start"]:f["byte_end"]].decode("utf-8", "replace")
    assert any(p.startswith("fact_span_differs_from_bank") for p in scan_template_record(r, BANK))


@pytest.mark.parametrize(("edit", "text", "why"), [
    ({"op": "typo", "at": 4, "before": "patient", "after": "pateint"}, "The patient", None),
    ({"op": "typo", "at": 4, "before": "patient", "after": "xatient"}, "The patient", "typo_not_a_single_slip"),
    ({"op": "typo", "at": 4, "before": "patient", "after": "pat"}, "The patient", "typo_not_a_single_slip"),
    ({"op": "typo", "at": 0, "before": "The p", "after": "The q"}, "The patient", "typo_not_a_single_slip"),
    ({"op": "typo", "at": 4, "before": "pain", "after": "pian"}, "The pain", "typo_not_a_single_slip"),  # < 5 letters
    ({"op": "punct", "at": 7, "before": ".", "after": ""}, "He came.", None),
    ({"op": "punct", "at": 2, "before": " ", "after": ""}, "He came.", "punct_not_a_noise_edit"),
    ({"op": "punct", "at": 7, "before": ".", "after": "!"}, "He came.", "punct_not_a_noise_edit"),
    ({"op": "punct", "at": 2, "before": ", ", "after": " "}, "Hi, there.", None),
    ({"op": "rewrite", "at": 0, "before": "He", "after": "She"}, "He came.", "unknown_edit_op"),
    ({"op": "typo", "at": 0, "before": "He", "after": "She", "note": 1}, "He came.", "edit_fields"),
    ({"op": "typo", "at": "0", "before": "He", "after": "She"}, "He came.", "edit_field_types"),
    ({"op": "typo", "at": 0, "before": ["He"], "after": "She"}, "He came.", "edit_field_types"),
    ({"op": "typo", "at": 0, "before": "", "after": "She "}, "He came.", "edit_does_not_apply"),
    ("not a dict", "He came.", "edit_fields"),
])
def test_edit_validator(edit, text, why):
    assert edit_problem(edit, text, {}) == why


def test_edit_validator_abbreviations():
    ab = BANK.abbreviations[0]
    text = f"There was {ab['full']} today."
    at = text.index(ab["full"])
    ok = {"op": "abbrev", "at": at, "before": ab["full"], "after": ab["abbr"]}
    assert edit_problem(ok, text, BANK.abbrev_map) is None
    assert edit_problem(ok | {"after": "XYZZY"}, text, BANK.abbrev_map) == "abbrev_not_in_bank"
    glued = "pre" + text
    assert edit_problem(ok | {"at": at + 3}, glued.replace("There was ", "There was-"),
                        BANK.abbrev_map) in ("abbrev_inside_a_word", "edit_does_not_apply")


def test_typo_outputs_cover_every_typo_the_generator_makes():
    import random

    from noise import typo_word
    rng = random.Random(0)
    for w in ("patient", "Troponin", "dyspnea", "elevation", "aaaaa"):
        outs = typo_outputs(w)
        assert w not in outs and all(o[0] == w[0] for o in outs)
        for _ in range(300):
            assert typo_word(w, rng)[0] in outs


def test_too_many_edits_per_unit_are_rejected():
    r = copy.deepcopy(next(x for x in TEMPLATES if any(u["flags"].get("edits") for u in x["provenance"]["units"])))
    u = next(u for u in r["provenance"]["units"] if u["flags"].get("edits"))
    e = u["flags"]["edits"][0]
    undo = {"op": e["op"], "at": e["at"], "before": e["after"], "after": e["before"]}
    u["flags"]["edits"] = [e, undo] * MAX_EDITS_PER_UNIT  # replays to the same text, but too many
    assert any(p.startswith("edit_rejected:too_many_edits") for p in scan_template_record(r, BANK))


def test_assembly_rejects_excluded_and_unknown_tiers_and_forged_templates(tmp_path):
    import subprocess
    import sys

    good = copy.deepcopy(_clean_template())
    forged = copy.deepcopy(good)
    forged["id"] = "synth-t-forged"
    u = next(u for u in forged["provenance"]["units"] if not u["facts"])
    old = forged["text"].encode("utf-8")[u["byte_start"]:u["byte_end"]].decode("utf-8")
    u["flags"]["edits"] = [{"op": "typo", "at": 0, "before": old, "after": "THIS SENTENCE WAS NOT MINED."}]
    _replace_unit_text(forged, u, "THIS SENTENCE WAS NOT MINED.")
    para = copy.deepcopy(good)
    para["tier"], para["id"] = "paraphrase", "synth-p-x"
    para["text"] += " "
    para["text_sha256"] = hashlib.sha256(para["text"].encode("utf-8")).hexdigest()
    odd = copy.deepcopy(para)
    odd["tier"] = "invented"
    odd["text"] += " "
    odd["text_sha256"] = hashlib.sha256(odd["text"].encode("utf-8")).hexdigest()
    tpl = tmp_path / "templates.jsonl"
    tpl.write_text("".join(json.dumps(x) + "\n" for x in (good, forged, para, odd)))
    data = tmp_path / "data"
    data.mkdir()
    out = tmp_path / "out"
    out.mkdir()
    manifest = HERE / "dataset_manifest.json"
    sample = HERE / "samples" / "sample_examples.jsonl"
    saved = manifest.read_bytes(), sample.read_bytes()
    try:
        res = subprocess.run([sys.executable, str(HERE / "assemble.py"), "--scratch", str(out), "--templates", str(tpl),
                              "--data-dir", str(data)], capture_output=True, text=True, cwd=HERE, check=True)
    finally:  # assemble.py rewrites the committed manifest and sample: put them back
        manifest.write_bytes(saved[0])
        sample.write_bytes(saved[1])
    rejected = json.loads(res.stdout)["rejected"]
    assert rejected.get("excluded_tier:paraphrase") == 1 and rejected.get("tier_not_allowed") == 1
    assert any(k.startswith("edit_rejected:typo_not_a_single_slip") for k in rejected), rejected
    kept = [json.loads(x) for f in ("train.jsonl", "dev.jsonl") for x in (out / f).read_text().splitlines()]
    assert [x["id"] for x in kept] == [good["id"]]


def test_canonical_check_uses_the_miners_xml_guard(tmp_path):
    from verify_dataset import verify_canonical
    real = {"provenance": {"pmcid": "PMC1", "xml_sha256": "0"}, "text": "x", "facts": []}
    for name, blob, why in (("bom", b"\xff\xfe<\x00a\x00/\x00>\x00", "wide_encoding_bom"),
                            ("nul", b"<a>\x00</a>", "nul_byte"),
                            ("lower-case entity", b'<!doctype a [<!entity x "y">]><a/>', "entity_declaration")):
        (tmp_path / "PMC1.xml").write_bytes(blob)
        assert verify_canonical(real, tmp_path) == [f"xml_refused:{why}"], name


@pytest.mark.skipif(XML is None, reason="set ADJ105_XML_DIR to the cached pool XML to re-mine")
def test_re_mining_reproduces_the_committed_banks(tmp_path):
    pool = json.loads((HERE.parent / "TRAIN_POOL.json").read_text())["records"]
    ids = {r["pmcid"] for r in pool}
    extra = sorted(p.name for p in XML.glob("*.xml") if p.stem not in ids)
    banks, _ = mine.mine(pool, XML, mine.load_exclusions(HERE / "phrasebank" / "exclusions.json"), extra)
    for kind, rows in banks.items():
        sha = mine.write_jsonl_gz(tmp_path / mine.FILES[kind], rows)
        assert sha == STATS["files_sha256_uncompressed"][mine.FILES[kind]], kind


# ---- 7. security review, round 2 ---------------------------------------------------------------------
def _one_unit_record(entry: dict, text: str, edits: list, spans: list[tuple[int, int]]) -> dict:
    """A one-unit template record built by hand (as a forger would), labelling ``entry``'s facts at
    ``spans`` (character offsets into ``text``) -- no verifier code is used to build it."""
    raw = text.encode("utf-8")
    facts = []
    for e, (cs, ce) in zip(entry["facts"], spans, strict=True):
        bs, be = len(text[:cs].encode("utf-8")), len(text[:ce].encode("utf-8"))
        facts.append({"predicate": e["predicate"], "polarity": e["polarity"], "quote": raw[bs:be].decode("utf-8"),
                      "byte_start": bs, "byte_end": be})
    unit = {"bank_id": entry["id"], "kind": entry["kind"], "byte_start": 0, "byte_end": len(raw),
            "facts": [[j, j] for j in range(len(entry["facts"]))], "flags": {"edits": edits}}
    return {"id": "synth-t-forged", "tier": "template", "text": text, "text_sha256": hashlib.sha256(raw).hexdigest(),
            "facts": facts, "provenance": {"kind": "synthetic", "units": [unit], "glue": []}, "meta": {}}


def test_poc3_chained_typos_cannot_turn_without_into_with():
    """poc3.py (MEDIUM): four edits, each a valid one-letter slip, turned "without ST-segment changes"
    into "with ST-segment changes" while the denial label stayed.  An edit may not touch characters an
    earlier edit wrote, so the second link of the chain is refused."""
    entry = next(e for e in BANK.facts if " without " in e["text"] and len(e["facts"]) == 1)
    t = entry["text"]
    w = t.index(" without ") + 1
    chain = [("without", "withut"), ("withut", "witht"), ("witht", "witth"), ("witth", "with")]
    edits = [{"op": "typo", "at": w, "before": b, "after": a} for b, a in chain]
    for b, a in chain:  # every link on its own *is* a single slip: the old check could not see the chain
        assert a in typo_outputs(b) or len(b) < 5
    text = t[:w] + "with" + t[w + len("without"):]
    f = entry["facts"][0]
    d = len("with") - len("without")
    span = (f["start"] + (d if f["start"] > w else 0), f["end"] + (d if f["end"] > w else 0))
    problems, _ = check_record(_one_unit_record(entry, text, edits, [span]), None, BANK)
    assert any(p.startswith("edit_rejected:edit_overlaps_an_earlier_edit") for p in problems), problems
    # the exact poc3 row, when it is in the bank
    if "fs-187edf6ac63e" in BANK.by_id:
        e2 = BANK.by_id["fs-187edf6ac63e"]
        w2 = e2["text"].index("without")
        edits2 = [{"op": "typo", "at": w2, "before": b, "after": a} for b, a in chain]
        text2 = e2["text"][:w2] + "with" + e2["text"][w2 + 7:]
        r2 = _one_unit_record(e2, text2, edits2, [(f2["start"], f2["end"]) for f2 in e2["facts"]])
        assert any("edit_rejected" in p for p in check_record(r2, None, BANK)[0])


def test_typo_must_be_a_whole_word_and_record_edit_limits_hold():
    entry = next(e for e in BANK.distractors if re.search(r"\b[a-z]{8,}\b", e["text"]))
    t = entry["text"]
    m = re.search(r"\b[a-z]{8,}\b", t)
    frag = m.group(0)[1:]  # the word without its first letter: a slip there would hit "the first letter"
    after = next(iter(sorted(typo_outputs(frag))))
    text = t[:m.start() + 1] + after + t[m.end():]
    r = _one_unit_record(entry, text, [{"op": "typo", "at": m.start() + 1, "before": frag, "after": after}], [])
    assert any(p.startswith("edit_rejected:typo_not_a_whole_word") for p in check_record(r, None, BANK)[0])
    # three typos in one record (the generator makes at most two), on three different whole words
    words = [mm for mm in re.finditer(r"\b[A-Za-z]{5,}\b", t)][:3]
    if len(words) == 3:
        edits, text, shift = [], t, 0
        for mm in words:
            w = mm.group(0)
            a = w[0] + w[2] + w[1] + w[3:]  # swap letters 2 and 3
            edits.append({"op": "typo", "at": mm.start() + shift, "before": w, "after": a})
            text = text[:mm.start() + shift] + a + text[mm.end() + shift:]
        r3 = _one_unit_record(entry, text, edits, [])
        assert any("too_many_typo_edits_in_record" in p for p in check_record(r3, None, BANK)[0])


def test_generator_never_re_edits_its_own_edit():
    from render import RenderError, edit_piece, make_unit

    entry = next(e for e in BANK.distractors if re.search(r"\b[a-z]{6,}\b", e["text"]))
    u = make_unit(entry, lambda: 0)
    p = u.pieces[0]
    m = re.search(r"\b[a-z]{6,}\b", p.text)
    edit_piece(u, p, m.start(), m.end(), m.group(0)[0] + m.group(0)[2:], "typo")
    with pytest.raises(RenderError):
        edit_piece(u, p, m.start(), m.start() + 3, "xyz", "typo")


def test_poc4_a_real_tier_record_needs_a_real_source():
    """poc4.py (LOW): a "real" record skipped the bank scan, so prose relabelled "real" passed."""
    txt = "This sentence was not mined from any article about chest pain."
    i = txt.index("chest pain")
    r = {"id": "synth-t-x", "tier": "real", "text": txt, "text_sha256": hashlib.sha256(txt.encode()).hexdigest(),
         "facts": [{"predicate": "unmapped", "polarity": "pending", "quote": "chest pain", "byte_start": i,
                    "byte_end": i + 10}],
         "provenance": {"kind": "synthetic", "units": [], "glue": []}, "meta": {}}
    problems, unchecked = check_record(r, None, BANK)
    assert {"real_without_valid_pmcid", "real_without_canonical_text_sha256", "real_with_template_markers"} <= set(problems)
    assert unchecked  # and the command line fails it unless --allow-unchecked-real is given (below)


def test_command_line_fails_unchecked_real_records(tmp_path):
    import subprocess
    import sys

    real = (DATA / "real.jsonl").read_text().splitlines()[0]
    f = tmp_path / "one_real.jsonl"
    f.write_text(real + "\n")
    cmd = [sys.executable, str(HERE / "verify_dataset.py"), str(f)]
    fail = subprocess.run(cmd, capture_output=True, text=True, cwd=HERE)
    assert fail.returncode == 1 and "real_not_checked_against_canonical_text" in fail.stdout
    ok = subprocess.run([*cmd, "--allow-unchecked-real"], capture_output=True, text=True, cwd=HERE)
    assert ok.returncode == 0 and "WARN" in ok.stderr
    if XML is not None:
        checked = subprocess.run([*cmd, "--xml-dir", str(XML)], capture_output=True, text=True, cwd=HERE)
        assert checked.returncode == 0, checked.stdout


def _assemble(tmp_path, template_rows: list[dict], real_rows: list[dict], *extra: str) -> dict:
    """Run assemble.py on hand-made inputs; return its "rejected" counts and the kept ids."""
    import subprocess
    import sys

    tpl = tmp_path / "templates.jsonl"
    tpl.write_text("".join(json.dumps(x) + "\n" for x in template_rows))
    data = tmp_path / "data"
    data.mkdir(exist_ok=True)
    (data / "real.jsonl").write_text("".join(json.dumps(x) + "\n" for x in real_rows))
    out = tmp_path / "out"
    out.mkdir(exist_ok=True)
    manifest, sample = HERE / "dataset_manifest.json", HERE / "samples" / "sample_examples.jsonl"
    saved = manifest.read_bytes(), sample.read_bytes()
    try:
        res = subprocess.run([sys.executable, str(HERE / "assemble.py"), "--scratch", str(out), "--templates", str(tpl),
                              "--data-dir", str(data), *extra], capture_output=True, text=True, cwd=HERE, check=True)
    finally:  # assemble.py rewrites the committed manifest and sample: put them back
        manifest.write_bytes(saved[0])
        sample.write_bytes(saved[1])
    kept = [json.loads(x)["id"] for f in ("train.jsonl", "dev.jsonl") for x in (out / f).read_text().splitlines()]
    return {"rejected": json.loads(res.stdout)["rejected"], "kept": kept}


def test_assembly_takes_each_tier_only_from_its_own_file(tmp_path):
    good_t = copy.deepcopy(_clean_template())
    reals = [json.loads(x) for x in (DATA / "real.jsonl").read_text().splitlines()]
    good_r = next(x for x in reals if x["facts"])
    forged = copy.deepcopy(good_r)  # prose relabelled "real", with template markers and no PMCID
    forged["id"], forged["text"] = "synth-t-x", good_r["text"] + " "
    forged["text_sha256"] = hashlib.sha256(forged["text"].encode()).hexdigest()
    forged["provenance"] = {"kind": "synthetic", "units": [], "glue": []}
    del forged["canonical_text_sha256"]
    res = _assemble(tmp_path, [good_t, good_r], [good_r, good_t, forged], "--allow-unchecked-real")
    rej = res["rejected"]
    assert rej.get("tier_real_in_the_template_file") == 1 and rej.get("tier_template_in_the_real_file") == 1
    assert {"real_without_valid_pmcid", "real_without_canonical_text_sha256", "real_with_template_markers"} <= set(rej)
    assert sorted(res["kept"]) == sorted([good_t["id"], good_r["id"]])


def test_assembly_fails_closed_on_unchecked_real_records(tmp_path):
    """Round-3 review (LOW): without --xml-dir, assemble admitted a fabricated "real" record."""
    reals = [json.loads(x) for x in (DATA / "real.jsonl").read_text().splitlines()]
    good_r = next(x for x in reals if x["facts"])
    res = _assemble(tmp_path, [], [good_r])
    assert res["kept"] == [] and res["rejected"].get("real_not_checked_against_canonical_text") == 1


@pytest.mark.skipif(XML is None, reason="set ADJ105_XML_DIR to re-check real records against the canonical text")
def test_assembly_with_xml_dir_rechecks_real_records(tmp_path):
    reals = [json.loads(x) for x in (DATA / "real.jsonl").read_text().splitlines()]
    good_r = next(x for x in reals if x["facts"])
    shifted = copy.deepcopy(good_r)  # still a valid record on its own, but no longer phase 0's slice
    shifted["id"] = good_r["id"] + "-shifted"
    shifted["excerpt_start_in_canonical"] += 1
    res = _assemble(tmp_path, [], [shifted, good_r], "--xml-dir", str(XML))  # shifted first: not a duplicate
    assert res["kept"] == [good_r["id"]] and res["rejected"].get("excerpt_not_canonical_slice") == 1


def test_poc5_nested_licences_are_linear_and_capped():
    """poc5.py (LOW): 8,000 nested <license> elements made a 6.4 GB string (each level copied the text)."""
    import time

    n, body = 8000, 800_000
    xml = b"<article>" + b"<license>" * n + b"x" * body + b"</license>" * n + b"</article>"
    root = mine.ET.fromstring(xml)
    t0 = time.time()
    s = mine.article_licence(root)
    assert time.time() - t0 < 2.0
    assert len(s) <= mine.LICENCE_ELEMENT_CHARS
    many = b"<article>" + b"<license>" + b"y" * 30_000 + b"</license>" * 1 + b"<license>z</license>" * 50_000 + b"</article>"
    assert len(mine.article_licence(mine.ET.fromstring(many))) <= mine.LICENCE_TOTAL_CHARS + 50_000


def test_clean_gate_mixed_case_names_and_numeric_dates(monkeypatch):
    common = {w: 50 for w in "the patient was seen by dr with chest pain on and had a rate of".split()}
    monkeypatch.setattr(mine, "LOWER_DOCS", __import__("collections").Counter(common))
    monkeypatch.setattr(mine, "INITIAL_DOCS", __import__("collections").Counter({"The": 50}))
    monkeypatch.setattr(mine, "CAPS_DOCS", __import__("collections").Counter({"BP": 50}))
    monkeypatch.setattr(mine, "MIXED_DOCS", __import__("collections").Counter({"SaO": 0}))
    assert mine.clean_reason("The patient was seen with chest pain.") is None  # control
    for name in ("McDonald", "O'Brien", "DeBakey"):
        assert mine.clean_reason(f"The patient was seen by {name} with chest pain.") == "proper_noun", name
    assert mine.clean_reason("The patient was seen on 3/14 with chest pain.") == "date"
    assert mine.clean_reason("The patient was seen 3/14 with chest pain.") == "date"
    assert mine.clean_reason("The patient was seen with chest pain on 12/03/2024.") in ("date", "year")
    for fine in ("The patient had chest pain rated 8/10.", "The patient had chest pain rated 5-7/10.",
                 "The patient had chest pain and a BP of 90/60.", "The patient had chest pain and SaO2 of 88%."):
        assert mine.clean_reason(fine) is None, fine
