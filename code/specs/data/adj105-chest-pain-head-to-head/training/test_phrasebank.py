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
