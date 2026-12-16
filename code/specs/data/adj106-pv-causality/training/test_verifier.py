"""test_verifier.py -- negative controls for verify_dataset.py.

A verifier that has never been seen to fail proves nothing.  Each control below takes a
known-good record, breaks exactly one thing, and asserts the verifier reports it.  The
good records come from the committed data files, so the controls also fail if the data
files go missing (they are not skipped).
"""

from __future__ import annotations

import copy
import gzip
import json
from pathlib import Path

import pytest
import verify_dataset as V
from common import char_to_byte_offsets, dumps, verify_span

DATA = Path(__file__).resolve().parent / "data"


def first(path: str, pred: str | None = None) -> dict:
    with gzip.open(DATA / path, "rt", encoding="utf-8") as fh:
        for ln in fh:
            r = json.loads(ln)
            if pred is None or any(f["predicate"] == pred for f in r["facts"]):
                return r
    raise AssertionError(path)


GOOD = [first("template.jsonl.gz", "dechallenge"), first("phee_train.jsonl.gz", "drug_ae_link")]


@pytest.mark.parametrize("rec", GOOD, ids=lambda r: r["tier"])
def test_good_records_pass(rec):
    assert V.check_record(rec, None)[0] == []


def mut(rec, fn):
    r = copy.deepcopy(rec)
    fn(r)
    return r


def fact(r, pred=None):
    return next(f for f in r["facts"] if pred is None or f["predicate"] == pred)


CONTROLS = {
    "offset_shifted": lambda r: fact(r).update(byte_start=fact(r)["byte_start"] + 1),
    "end_shifted": lambda r: fact(r).update(byte_end=fact(r)["byte_end"] + 1),
    "negative_start": lambda r: fact(r).update(byte_start=-1),
    "reversed": lambda r: fact(r).update(byte_start=fact(r)["byte_end"], byte_end=fact(r)["byte_start"]),
    "end_past_text": lambda r: fact(r).update(byte_end=10**9),
    "bool_start": lambda r: fact(r).update(byte_start=True, byte_end=5, quote=r["text"][1:5]),
    "float_offset": lambda r: fact(r).update(byte_start=float(fact(r)["byte_start"])),
    "string_offset": lambda r: fact(r).update(byte_start=str(fact(r)["byte_start"])),
    "empty_quote": lambda r: fact(r).update(quote="", byte_end=fact(r)["byte_start"]),
    "quote_wrong": lambda r: fact(r).update(quote=fact(r)["quote"][::-1]),
    "unknown_predicate": lambda r: fact(r).update(predicate="diagnosis"),
    "bad_polarity": lambda r: fact(r).update(polarity="maybe"),
    "stored_not_reported": lambda r: fact(r).update(polarity="not_reported"),
    "text_edited": lambda r: r.update(text=r["text"] + " "),
    "hash_edited": lambda r: r.update(text_sha256="0" * 64),
    "bad_tier": lambda r: r.update(tier="gold"),
    "bad_split": lambda r: r.update(split="dev"),
    "duplicate_id": lambda r: r["facts"].append(copy.deepcopy(r["facts"][0])),
    "facts_missing": lambda r: r.pop("facts"),
}


@pytest.mark.parametrize("name", sorted(CONTROLS))
@pytest.mark.parametrize("rec", GOOD, ids=lambda r: r["tier"])
def test_negative_control_is_caught(rec, name):
    assert V.check_record(mut(rec, CONTROLS[name]), None)[0], name


def test_item_value_outside_vocabulary_and_negated_item_are_caught():
    t = GOOD[0]
    assert V.check_record(mut(t, lambda r: fact(r, "dechallenge").update(value="improved")), None)[0]
    assert V.check_record(mut(t, lambda r: fact(r, "dechallenge").update(polarity="negated")), None)[0]
    assert V.check_record(mut(t, lambda r: fact(r, "ae_mention").update(value="suspect")), None)[0]  # value where none allowed


def test_link_args_must_point_at_drug_and_event_facts():
    p = GOOD[1]
    link = fact(p, "drug_ae_link")
    other = next(f for f in p["facts"] if f["predicate"] not in ("drug_mention", "ae_mention", "drug_ae_link"))
    assert V.check_record(mut(p, lambda r: fact(r, "drug_ae_link").update(args={"drugs": [other["id"]], "events": link["args"]["events"]})), None)[0]
    assert V.check_record(mut(p, lambda r: fact(r, "drug_ae_link").pop("args")), None)[0]
    assert V.check_record(mut(p, lambda r: fact(r, "drug_ae_link").update(args={"drugs": ["nope"], "events": ["nope"]})), None)[0]


def test_verifier_is_strict_where_python_slicing_is_not():
    raw = b"hello world"
    assert raw[-5:] == b"world" and not verify_span(raw, -5, 11, "world")
    assert raw[6:99] == b"world" and not verify_span(raw, 6, 99, "world")
    assert raw[True:5] == b"ello" and not verify_span(raw, True, 5, "ello")
    assert verify_span(raw, 6, 11, "world")


def test_non_ascii_offsets_are_bytes_not_characters():
    text = "Café au lait: rash on day 3"
    (b,) = char_to_byte_offsets(text, [(text.index("rash"), text.index("rash") + 4)])
    raw = text.encode()
    assert b[0] == text.index("rash") + 1  # the é is two bytes
    assert verify_span(raw, b[0], b[1], "rash")
    assert not verify_span(raw, text.index("rash"), text.index("rash") + 4, "rash")


def test_cli_rejects_garbage_lines(tmp_path):
    p = tmp_path / "bad.jsonl"
    p.write_text('not json\n[1,2]\n{"id": 1}\n')
    assert V.main([str(p), "--allow-subset"]) == 1


def test_cli_passes_a_good_file(tmp_path):
    p = tmp_path / "template.jsonl"  # a record must sit in its own tier's file
    p.write_text(dumps(GOOD[0]) + "\n")  # one canonical line
    assert V.main([str(p), "--allow-unpinned-files", "--allow-subset"]) == 0
    assert V.main([str(p), "--allow-subset"]) == 1  # not the bytes data/manifest.json pins: fails unless explicitly allowed


def test_cli_passes_the_committed_template_file_as_a_declared_subset():
    # one pinned file of several: --allow-subset says so (the full command is test_round3_* in test_attribution.py)
    assert V.main([str(DATA / "template.jsonl.gz"), "--allow-subset"]) == 0
    assert V.main([str(DATA / "template.jsonl.gz")]) == 1  # the other pinned files were not checked


def test_real_records_without_xml_are_flagged_unchecked(tmp_path):
    t = copy.deepcopy(GOOD[0])
    t["id"] = "real-PMC1"
    assert V.check_record(t, None)[1] is True


# ---------------------------------------------------------------------------
# real_naranjo records: re-derived from the source XML (--xml-dir)
# ---------------------------------------------------------------------------
def _real(tmp_path, monkeypatch):
    import collections

    import extract_real as ex
    import test_extract as TE

    rows, _ = TE.score_rows(["yes", "yes", "yes", "dk", "no", "dk", "dk", "dk", "yes", "yes"])
    xml = TE.doc([TE.table(rows)])
    rec = ex.extract_doc("PMC123", xml, TE.META, collections.Counter())
    (tmp_path / "PMC123.xml").write_bytes(xml)
    # the fetch's index: the search metadata verify_source feeds to extract_doc (never the record's own)
    (tmp_path / "index.json").write_text(json.dumps({"docs": {"PMC123": {**TE.META, "pmcid": "PMC123"}}}))
    # the hand-built article is not in data/real_naranjo_stats.json: give the verifier a manifest that lists it
    monkeypatch.setattr(V, "real_stats", lambda: {"ids": [rec["id"]], "canonical_text_sha256": {
        "PMC123": rec["provenance"]["canonical_text_sha256"]}, "provenance_metadata": {
        "PMC123": {k: rec["provenance"][k] for k in V.REAL_META_FIELDS}}})
    return rec, xml


def test_real_record_passes_against_its_source(tmp_path, monkeypatch):
    rec, _ = _real(tmp_path, monkeypatch)
    assert V.check_record(rec, tmp_path) == ([], False)


def test_real_record_negative_controls(tmp_path, monkeypatch):
    rec, xml = _real(tmp_path, monkeypatch)

    def bad(r, d=tmp_path):
        p, _ = V.check_record(r, d)
        return p

    assert bad(mut(rec, lambda r: r["provenance"].update(pmcid="../PMC123")))  # path traversal
    assert bad(mut(rec, lambda r: r["provenance"].update(pmcid="PMC12345678901")))  # 11 digits
    assert bad(mut(rec, lambda r: r["provenance"].update(pmcid="PMC999")))  # no such file: io error, not a crash
    assert bad(mut(rec, lambda r: r["provenance"].update(xml_sha256="0" * 64)))
    assert bad(mut(rec, lambda r: r["provenance"].update(firstPublicationDate="2026-07-01")))
    # tamper with the XML on disk: hash, then licence
    (tmp_path / "PMC123.xml").write_bytes(xml.replace(b"A case", b"B case"))
    assert bad(rec)
    (tmp_path / "PMC123.xml").write_bytes(xml.replace(b"/by/4.0/", b"/by-nc/4.0/"))
    assert bad(rec)
    (tmp_path / "PMC123.xml").write_bytes(b'<!DOCTYPE a [<!ENTITY x "y">]>' + xml)
    assert "entity_declaration" in bad(rec)
    (tmp_path / "PMC123.xml").write_bytes(xml)
    assert bad(rec) == []  # restored: the controls above failed for their own reasons


def test_real_search_metadata_comes_from_the_fetch_index_not_the_record(tmp_path, monkeypatch):
    """Security review round 2, pocA: extract_doc took date / pubType / title / doi / journal from the record
    itself, so a forged attribution or date always recomputed.  They now come from ``xml_dir/index.json``."""
    import test_extract as TE

    rec, _ = _real(tmp_path, monkeypatch)
    assert V.check_record(rec, tmp_path) == ([], False)

    def with_index(obj) -> list[str]:
        monkeypatch.setattr(V, "_EPMC_INDEX", {})  # the index is cached per directory
        (tmp_path / "index.json").write_text(obj if isinstance(obj, str) else json.dumps(obj))
        return V.check_record(rec, tmp_path)[0]

    meta = {**TE.META, "pmcid": "PMC123"}
    assert any(x.startswith("record_differs") for x in with_index({"docs": {"PMC123": {**meta, "title": "Other case"}}}))
    assert any(x.startswith("record_differs") for x in with_index({"docs": {"PMC123": {**meta, "doi": "10.1/other"}}}))
    assert with_index({"docs": {"PMC123": {**meta, "firstPublicationDate": "2026-07-01"}}}) == ["date_not_before_cutoff"]
    assert with_index({"docs": {"PMC123": {**meta, "pmcid": "PMC124"}}}) == ["epmc_index_missing_or_invalid"]
    assert with_index({"docs": {"PMC124": {**meta, "pmcid": "PMC124"}}}) == ["epmc_index_has_no_valid_entry_for_pmcid"]
    assert with_index({"docs": {"../x": meta}}) == ["epmc_index_missing_or_invalid"]
    assert with_index('{"docs": {"PMC123": {}}, "docs": {}}') == ["epmc_index_missing_or_invalid"]  # duplicate key
    monkeypatch.setattr(V, "_EPMC_INDEX", {})
    (tmp_path / "index.json").unlink()
    assert V.check_record(rec, tmp_path)[0] == ["epmc_index_missing_or_invalid"]
    assert with_index({"docs": {"PMC123": meta}}) == []  # restored


def test_real_record_wrong_value_for_its_row_is_caught(tmp_path, monkeypatch):
    rec, _ = _real(tmp_path, monkeypatch)
    f = next(f for f in rec["facts"] if f["predicate"] == "alternative_causes")
    assert f["value"] == "absent"
    flipped = mut(rec, lambda r: next(g for g in r["facts"] if g["predicate"] == "alternative_causes").update(value="present"))
    assert V.check_record(flipped, tmp_path)[0]
    # a fact quoting a different row than its predicate claims
    swapped = mut(rec, lambda r: next(g for g in r["facts"] if g["predicate"] == "dechallenge").update(predicate="rechallenge"))
    assert V.check_record(swapped, tmp_path)[0]
    # a shifted range into the same text
    shifted = mut(rec, lambda r: r["facts"][0].update(byte_start=r["facts"][0]["byte_start"] + 1))
    assert V.check_record(shifted, tmp_path)[0]


# ---------------------------------------------------------------------------
# verify_dataset resource limits and the real-id manifest check
# ---------------------------------------------------------------------------
def _write_gz(path, data: bytes):
    with gzip.open(path, "wb") as fh:
        fh.write(data)


def test_overlong_line_is_a_failure_not_a_memory_event(tmp_path, monkeypatch):
    monkeypatch.setattr(V, "MAX_LINE", 1000)
    p = tmp_path / "long.jsonl"
    p.write_text("x" * 5000 + "\n")
    assert V.main([str(p), "--allow-subset"]) == 1


def test_truncated_corrupt_and_non_utf8_files_fail_cleanly(tmp_path):
    good = (json.dumps(GOOD[0]) + "\n").encode() * 50
    full = tmp_path / "ok.jsonl.gz"
    _write_gz(full, good)
    trunc = tmp_path / "trunc.jsonl.gz"
    trunc.write_bytes(full.read_bytes()[:-20])
    assert V.main([str(trunc), "--allow-subset"]) == 1  # EOFError
    junk = tmp_path / "junk.jsonl.gz"
    junk.write_bytes(b"not gzip at all")
    assert V.main([str(junk), "--allow-subset"]) == 1  # OSError (BadGzipFile)
    bad = tmp_path / "bad.jsonl"
    bad.write_bytes(b"\xff\xfe\x00bad\n")
    assert V.main([str(bad), "--allow-subset"]) == 1  # UnicodeDecodeError
    assert V.main([str(tmp_path / "missing.jsonl"), "--allow-subset"]) == 1


def test_decompression_bomb_stops_at_the_total_limit(tmp_path, monkeypatch):
    monkeypatch.setattr(V, "MAX_TOTAL", 10_000)
    p = tmp_path / "bomb.jsonl.gz"
    _write_gz(p, (json.dumps(GOOD[0]) + "\n").encode() * 200)
    assert V.main([str(p), "--allow-subset"]) == 1


def test_a_real_record_cannot_silently_disappear(tmp_path):
    src = DATA / "real_naranjo.jsonl.gz"
    lines = gzip.open(src, "rt", encoding="utf-8").read().splitlines()
    full = tmp_path / "real_naranjo.jsonl.gz"
    full.write_bytes(src.read_bytes())  # the committed, pinned bytes
    assert V.main([str(full), "--allow-unchecked-real", "--allow-subset"]) == 0
    # the copies below are not the pinned bytes; --allow-unpinned-files isolates the id-set check
    short = tmp_path / "short" / "real_naranjo.jsonl.gz"
    short.parent.mkdir()
    _write_gz(short, ("\n".join(lines[1:]) + "\n").encode())
    assert V.main([str(short), "--allow-unchecked-real", "--allow-unpinned-files", "--allow-subset"]) == 1
    renamed = tmp_path / "renamed" / "real_naranjo.jsonl.gz"
    renamed.parent.mkdir()
    first = json.loads(lines[0])
    first["id"] = "real-PMC9"
    _write_gz(renamed, ("\n".join([dumps(first), *lines[1:]]) + "\n").encode())
    assert V.main([str(renamed), "--allow-unchecked-real", "--allow-unpinned-files", "--allow-subset"]) == 1
    _write_gz(renamed, ("\n".join(lines) + "\n").encode())  # same records, re-gzipped: only the pin differs
    assert V.main([str(renamed), "--allow-unchecked-real", "--allow-unpinned-files", "--allow-subset"]) == 0
    assert V.main([str(renamed), "--allow-unchecked-real", "--allow-subset"]) == 1


def test_real_record_id_split_and_meta_are_bound_to_the_source(tmp_path, monkeypatch):
    # Facts untouched, but a field that derives from the source is edited.  Moving a
    # document between splits is the one that matters most: it would leak into test.
    rec, _ = _real(tmp_path, monkeypatch)
    other = {"train": "test", "validation": "test", "test": "train"}[rec["split"]]
    for name, edit in [
        ("split flip", lambda r: r.update(split=other)),
        ("id rename", lambda r: r.update(id="real-PMC124")),
        ("stated total", lambda r: r["meta"].update(stated_total=13)),
        # the search metadata (the CC BY attribution and the cut-off date) comes from the fetch's
        # index.json, never from the record (security review round 2, pocA)
        ("title", lambda r: r["provenance"].update(title="FORGED")),
        ("doi", lambda r: r["provenance"].update(doi="FORGED")),
        ("journal", lambda r: r["provenance"].update(journal="FORGED")),
        ("pubType", lambda r: r["provenance"].update(pubType="case-report; FORGED")),
        ("date", lambda r: r["provenance"].update(firstPublicationDate="2023-01-01")),
    ]:
        p, _ = V.check_record(mut(rec, edit), tmp_path)
        assert any(x.startswith("record_differs") for x in p), (name, p)


def test_deleting_every_real_record_or_the_stats_file_fails(tmp_path, monkeypatch):
    empty = tmp_path / "real_naranjo.jsonl.gz"
    _write_gz(empty, b"")
    assert V.main([str(empty), "--allow-subset"]) == 1  # all real records gone: the id check still runs
    gone = tmp_path / "nostats"
    gone.mkdir()
    monkeypatch.setattr(V, "__file__", str(gone / "verify_dataset.py"))
    src = DATA / "real_naranjo.jsonl.gz"
    assert V.main([str(src), "--allow-subset"]) == 1  # stats file missing: a failure, not a silent skip


def test_deeply_nested_json_line_fails_the_line_cleanly(tmp_path):
    p = tmp_path / "deep.jsonl"
    p.write_text("[" * 200_000 + "]" * 200_000 + "\n")
    assert V.main([str(p), "--allow-subset"]) == 1
