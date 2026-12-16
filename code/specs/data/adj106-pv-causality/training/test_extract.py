"""test_extract.py -- the real-data extractor on small hand-written JATS documents.

Each case pins one rule of extract_real.py: layouts it must read, layouts it must refuse,
and the safety checks (entity, licence, date, multiple tables, total mismatch).
"""

from __future__ import annotations

import collections

import extract_real as ex
from common import verify_record

Q = [
    "Are there previous conclusive reports on this reaction?",
    "Did the adverse event appear after the suspected drug was administered?",
    "Did the adverse event improve when the drug was discontinued or a specific antagonist was administered?",
    "Did the adverse event reappear when the drug was readministered?",
    "Are there alternative causes that could on their own have caused the reaction?",
    "Did the reaction reappear when a placebo was given?",
    "Was the drug detected in blood or other fluids in concentrations known to be toxic?",
    "Was the reaction more severe when the dose was increased or less severe when the dose was decreased?",
    "Did the patient have a similar reaction to the same or similar drugs in any previous exposure?",
    "Was the adverse event confirmed by any objective evidence?",
]
PTS = [("+1", "0", "0"), ("+2", "-1", "0"), ("+1", "0", "0"), ("+2", "-1", "0"), ("-1", "+2", "0"),
       ("-1", "+1", "0"), ("+1", "0", "0"), ("+1", "0", "0"), ("+1", "0", "0"), ("+1", "0", "0")]
LIC = "http://creativecommons.org/licenses/by/4.0/"
META = {"firstPublicationDate": "2024-05-01", "pubType": "journal article; case reports", "doi": "10.1/x", "title": "t", "journal": "J"}


def cell(t):
    return f"<td>{t}</td>"


def table(rows, caption="Naranjo scale"):
    body = "".join("<tr>" + "".join(cell(c) for c in r) + "</tr>" for r in rows)
    return f"<table-wrap><caption><title>{caption}</title></caption><table>{body}</table></table-wrap>"


def doc(tables, lic=LIC, extra=""):
    return (f'<?xml version="1.0"?><article xmlns:xlink="http://www.w3.org/1999/xlink"><front><article-meta>'
            f'<title-group><article-title>A case</article-title></title-group>'
            f'<permissions><license xlink:href="{lic}"/></permissions></article-meta></front>'
            f'<body><sec><title>Case</title><p>A man developed a rash after a drug.{extra}</p>{"".join(tables)}</sec></body></article>').encode()


def score_rows(answers, total=None, with_total=True):
    """Yes/No/DK point columns + Score column; ``answers`` are yes/no/dk per item."""
    rows = [["Question", "Yes", "No", "Do not know", "Score"]]
    s = 0
    for i, a in enumerate(answers):
        y, n, d = PTS[i]
        aw = {"yes": y, "no": n, "dk": d}[a]
        s += int(aw)
        rows.append([f"({i + 1}) {Q[i]}", y, n, d, aw])
    if with_total:
        rows.append(["Total", "", "", "", str(s if total is None else total)])
    return rows, s


def run(xml, meta=META):
    log = collections.Counter()
    return ex.extract_doc("PMC123", xml, meta, log), log


def test_score_layout_reads_unique_answers_and_skips_ambiguous_zeros():
    ans = ["yes", "yes", "yes", "dk", "no", "dk", "no", "dk", "yes", "yes"]
    rows, total = score_rows(ans)
    r, _ = run(doc([table(rows)]))
    assert r and verify_record(r) == []
    got = {k: (v["answer"], v["method"]) for k, v in r["meta"]["item_answers"].items()}
    assert got["2"] == ("yes", "score") and got["4"] == ("dk", "score") and got["5"] == ("no", "score")
    assert got["7"] == (None, "ambiguous_zero") and got["8"] == (None, "ambiguous_zero")  # 0 = no or dk
    assert r["meta"]["stated_total"] == r["meta"]["computed_total"] == total
    vals = {f["predicate"]: f["value"] for f in r["facts"]}
    assert vals["temporal_sequence"] == "compatible" and vals["alternative_causes"] == "absent"
    assert vals["rechallenge"] == "not_done" and "drug_level_toxic" not in vals


def test_every_quote_is_the_table_row_in_the_canonical_text():
    rows, _ = score_rows(["yes"] * 10)
    r, _ = run(doc([table(rows)]))
    raw = r["text"].encode()
    for f in r["facts"]:
        assert raw[f["byte_start"]:f["byte_end"]].decode() == f["quote"]
        assert f["quote"].count(" | ") >= 3


def test_explicit_word_columns():
    rows = [["#", "Question", "Answer"]] + [[str(i + 1), Q[i], a] for i, a in
                                              enumerate(["Yes", "Yes", "Yes", "Do not know", "No", "Not done", "No", "No", "Yes", "Yes"])]
    assert run(doc([table(rows)]))[1]["no_total_to_verify"] == 1  # no printed total: refused, not guessed
    rows.append(["", "Total score", "8"])
    r, _ = run(doc([table(rows)]))
    assert r
    got = {k: v["answer"] for k, v in r["meta"]["item_answers"].items()}
    assert got["4"] == "dk" and got["5"] == "no" and got["6"] == "dk" and got["7"] == "no"
    assert {f["predicate"]: f["value"] for f in r["facts"]}["rechallenge"] == "not_done"
    assert r["meta"]["stated_total"] == 8 and r["meta"]["total_checked"] is True


def test_mark_columns_one_cell_per_row():
    rows = [["Question", "Yes", "No", "Don't know"]]
    marks = [(0, "yes"), (0, "yes"), (0, "yes"), (2, "dk"), (1, "no"), (2, "dk"), (1, "no"), (1, "no"), (0, "yes"), (0, "yes")]
    for i, (c, _) in enumerate(marks):
        row = [Q[i], "", "", ""]
        row[1 + c] = "X"
        rows.append(row)
    rows.append(["Total", "", "", "8"])
    r, _ = run(doc([table(rows)]))
    assert r and {k: v["method"] for k, v in r["meta"]["item_answers"].items()} == {str(i): "mark" for i in range(1, 11)}


def test_total_mismatch_is_dropped_not_repaired():
    rows, total = score_rows(["yes"] * 10, total=3)
    r, log = run(doc([table(rows)]))
    assert r is None and log["total_mismatch"] == 1


def test_negative_totals_and_unicode_minus():
    rows, total = score_rows(["no", "no", "no", "no", "yes", "yes", "no", "no", "no", "no"])
    rows = [[c.replace("-", "−") if isinstance(c, str) else c for c in r] for r in rows]
    r, _ = run(doc([table(rows)]))
    assert total == -4  # Q2 -1, Q4 -1, Q5 -1, Q6 -1
    assert r and r["meta"]["stated_total"] == -4 and r["meta"]["computed_total"] == -4


def test_two_item_tables_are_refused():
    rows, _ = score_rows(["yes"] * 10)
    r, log = run(doc([table(rows), table(rows)]))
    assert r is None and log["multiple_item_tables"] == 1


def test_no_table_and_too_few_items():
    r, log = run(doc([]))
    assert r is None and log["no_item_table"] == 1
    rows, _ = score_rows(["yes"] * 10)
    r, log = run(doc([table(rows[:4])]))
    assert r is None


def test_safety_gates():
    rows, _ = score_rows(["yes"] * 10)
    ok = doc([table(rows)])
    assert run(ok)[0]
    assert run(doc([table(rows)], lic="http://creativecommons.org/licenses/by-nc/4.0/"))[1]["licence_rejected"] == 1
    assert run(doc([table(rows)], lic="http://creativecommons.org/licenses/by-nd/4.0/"))[1]["licence_rejected"] == 1
    assert run(doc([table(rows)], lic="http://creativecommons.org/licenses/by-sa/4.0/"))[0]
    assert run(doc([table(rows)], lic="https://example.com/all-rights"))[0] is None
    assert run(ok, META | {"firstPublicationDate": "2026-07-01"})[1]["not_before_cutoff"] == 1
    assert run(ok, META | {"firstPublicationDate": "2026-06-30"})[0]
    assert run(ok, META | {"pubType": "journal article; review", "title": "A review of drugs"})[1]["not_typed_case_report"] == 1
    assert run(ok, META | {"pubType": "research-article", "title": "Rash in a patient on X"})[0]["provenance"]["case_typed_by"] == "title"
    assert run(b'<!DOCTYPE a [<!ENTITY x "y">]>' + ok)[1]["entity_declaration"] == 1
    assert ex.extract_doc("../etc", ok, META, collections.Counter()) is None
    assert ex.extract_doc("PMC12345678901", ok, META, collections.Counter()) is None  # 11 digits
    assert run(b"<article><unclosed>")[1]["xml_parse_error"] == 1


def test_score_answer_is_none_when_two_columns_print_the_awarded_value():
    assert ex.score_answer({"yes": 1, "no": 0, "dk": 0}, 0) is None
    assert ex.score_answer({"yes": 1, "no": 0, "dk": 0}, 1) == "yes"
    assert ex.score_answer({"yes": 2, "no": -1, "dk": 0}, -1) == "no"
    assert ex.score_answer({"yes": 2, "no": -1, "dk": 0}, 0) == "dk"
    assert ex.score_answer({"yes": 2, "no": -1, "dk": 0}, 7) is None


def test_extraction_is_deterministic():
    rows, _ = score_rows(["yes"] * 10)
    a, _ = run(doc([table(rows)]))
    b, _ = run(doc([table(rows)]))
    assert a == b


def test_licence_text_forms():
    ok = ex.licence_ok
    assert ok("http://creativecommons.org/licenses/by/4.0/") and ok("https://creativecommons.org/licenses/by-sa/3.0")
    assert ok("This is an open access article distributed under the terms of the Creative Commons Attribution License, which permits")
    assert ok("distributed under the Creative Commons Attribution-ShareAlike 4.0 International License")
    assert not ok("This work is licensed under and Creative Commons Attribution-NonCommercial 4.0 International License.")
    assert not ok("Creative Commons Attribution-NoDerivs License")
    assert not ok("http://creativecommons.org/licenses/by-nc/4.0/") and not ok("http://creativecommons.org/licenses/by-nc-nd/4.0/")
    assert not ok("All rights reserved") and not ok(None) and not ok("")


def test_unlabelled_score_column_and_misspelt_header():
    ans = ["yes", "yes", "yes", "dk", "no", "dk", "dk", "dk", "dk", "yes"]
    rows, total = score_rows(ans)
    rows[0][4] = "Ertapenem encephalopathy"  # the score column carries the drug name, not "Score"
    r, _ = run(doc([table(rows)]))
    assert r and r["meta"]["item_answers"]["2"]["answer"] == "yes"
    rows, _ = score_rows(ans)
    rows[0][3] = "Don’t konw"  # misspelt don't-know header
    r, _ = run(doc([table(rows)]))
    assert r and r["meta"]["item_answers"]["4"]["answer"] == "dk"


def test_blank_scale_states_no_answers_and_is_refused():
    rows = [["Question", "Yes", "No", "Do not know"]] + [[Q[i], *PTS[i]] for i in range(10)]
    r, log = run(doc([table(rows)]))
    assert r is None and log["table_states_no_answers"] == 1


def test_authors_own_arithmetic_error_is_not_trusted():
    rows, total = score_rows(["yes"] * 10)
    rows[2][4] = 1  # the awarded cell for item 2 says 1, though yes prints +2
    r, log = run(doc([table(rows)]))
    assert r is None and log["total_mismatch"] == 1


# ---------------------------------------------------------------------------
# hardening: ReDoS, hostile encodings, deep XML, index.json validation, e-mail redaction
# ---------------------------------------------------------------------------
def test_answer_of_is_linear_on_long_punctuation_runs():
    import time

    t0 = time.perf_counter()
    assert ex.answer_of("." * 1_000_000 + "x") is None
    assert ex.answer_of("(" * 1_000_000 + "yes") is None  # cut at MAX_CELL before the strip
    assert ex.item_of("a" * 1_000_000) is None
    assert time.perf_counter() - t0 < 1.0
    assert ex.answer_of("  (Yes). ") == "yes" and ex.answer_of("[No]:") == "no"


def test_hostile_encodings_are_rejected_before_parsing():
    rows, _ = score_rows(["yes"] * 10)
    good = doc([table(rows)])
    assert run(good)[0]
    utf16 = good.decode().replace("<?xml version=\"1.0\"?>", "").encode("utf-16")  # BOM + wide chars
    assert run(utf16)[1]["wide_encoding_bom"] == 1
    assert run(good.decode().encode("utf-16-le"))[1]["nul_byte"] == 1  # wide, no BOM: ENTITY hidden from a byte search
    evil = b'<!DOCTYPE a [<!entity x "y">]>' + good  # lower-case spelling
    assert run(evil)[1]["entity_declaration"] == 1
    assert run(b"garbage" + good)[1]["not_ascii_compatible_start"] == 1
    assert run(b"\xef\xbb\xbf" + good)[0]  # a UTF-8 BOM is fine


def test_deeply_nested_xml_is_a_per_document_failure():
    deep = b"<article><body>" + b"<sec>" * 20000 + b"</sec>" * 20000 + b"</body></article>"
    r, log = run(deep)
    assert r is None and log["xml_parse_error"] == 1


def test_index_pmcids_are_validated_before_use(tmp_path, monkeypatch):
    import json
    import sys

    (tmp_path / "index.json").write_text(json.dumps({"docs": {
        "../../etc/passwd": {"pmcid": "../../etc/passwd"}, "PMC1": {"pmcid": "PMC2; rm"}, "PMC3": "not a dict"}}))
    out = tmp_path / "out"
    monkeypatch.setattr(sys, "argv", ["x", "--xml-dir", str(tmp_path), "--out", str(out)])
    ex.main()
    import json as _j
    st = _j.loads((out / "real_naranjo_stats.json").read_text())
    assert st["rejections"]["bad_pmcid_in_index"] == 3 and st["admitted"] == 0


def test_author_emails_are_redacted_deterministically_and_verifiably(tmp_path):
    import canon_tables

    rows, _ = score_rows(["yes"] * 10)
    xml = doc([table(rows)], extra=" Correspondence: Jane.Doe+x@hospital-example.org, or j_d@a.b.co.uk.")
    r, _ = run(xml)
    assert r and "@" not in r["text"] and r["text"].count("[email redacted]") == 2
    assert len(canon_tables.EMAIL_RE.findall(canon_tables.canonicalize_unredacted(xml))) == 2
    assert canon_tables.canonicalize(xml) == r["text"]  # recomputation reproduces the stored bytes
    import time

    t0 = time.perf_counter()
    canon_tables.redact("a" * 200_000 + "@" + "b" * 200_000)  # bounded quantifiers: no quadratic scan
    assert time.perf_counter() - t0 < 1.0
