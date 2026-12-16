"""test_verifier.py -- negative controls for verify_dataset / assemble.verify.

Each control is a tampered record that MUST be rejected; each prints its verdict.
The canonical-text controls need the XML cache:  ADJ105_XML_DIR=/path python3 test_verifier.py
(without it they are reported as SKIPPED, never as passed).
"""

from __future__ import annotations

import copy
import json
import os
from pathlib import Path

from common import sha256_hex
from verify_dataset import check_record

HERE = Path(__file__).resolve().parent
XML = Path(os.environ["ADJ105_XML_DIR"]) if os.environ.get("ADJ105_XML_DIR") else None
REAL = [json.loads(ln) for ln in open(HERE / "data" / "real.jsonl", encoding="utf-8")]
SAMPLE = [json.loads(ln) for ln in open(HERE / "samples" / "sample_examples.jsonl", encoding="utf-8")]
TEMPLATE = next(r for r in SAMPLE if r["tier"] == "template")


def run(name, rec, needs_xml=False):
    if needs_xml and XML is None:
        print(f"SKIPPED  {name}  (set ADJ105_XML_DIR)")
        return
    problems, _ = check_record(rec, XML)
    assert problems, f"{name}: tampered record was ACCEPTED"
    print(f"REJECTED {name}: {problems[:2]}")


def local(rec, **kw):
    r = copy.deepcopy(rec)
    r["facts"][0].update(kw)
    return r


def test_all():
    t = TEMPLATE
    q = t["facts"][0]["quote"]
    n = len(t["text"].encode())
    # make a record whose last fact quote equals the text's tail (negative-offset attack)
    tail = copy.deepcopy(t)
    tail["facts"][0].update(quote=t["text"][-3:], byte_start=-3, byte_end=n)
    run("negative range (-3:n, quote = text tail)", tail)
    run("reversed range (end < start)", local(t, byte_start=t["facts"][0]["byte_end"], byte_end=t["facts"][0]["byte_start"]))
    run("start == end with empty quote", local(t, quote="", byte_end=t["facts"][0]["byte_start"]))
    tail2 = copy.deepcopy(t)
    tail2["facts"][0].update(quote=t["text"][-4:], byte_start=n - 4, byte_end=n + 50)
    run("end past the text (clamped by slicing)", tail2)
    one = copy.deepcopy(t)
    ch = t["text"][1]
    one["facts"][0].update(quote=ch, byte_start=True, byte_end=2)
    run("bool offset (True == 1)", one)
    assert q  # the untampered record passes
    assert not check_record(t, XML)[0]
    print("ACCEPTED (control) untampered template record")

    real = REAL[0]
    assert XML is None or not check_record(real, XML)[0]
    sh = copy.deepcopy(real)
    sh["facts"][0]["canon_byte_start"] += 1
    sh["facts"][0]["canon_byte_end"] += 1
    run("canonical range shifted by 1", sh, True)
    ed = copy.deepcopy(real)
    ed["text"] = ed["text"].replace("a", "b", 1)
    ed["text_sha256"] = sha256_hex(ed["text"].encode())
    for f in ed["facts"]:  # keep local ranges valid if the edit hit a quote
        f["quote"] = ed["text"].encode()[f["byte_start"]:f["byte_end"]].decode()
    run("excerpt text edited together with its text_sha256", ed, True)
    fl = copy.deepcopy(real)
    fl["tier"] = "template"
    # a bare tier flip is caught by the phase-1b provenance scan (a template record must name its mined units)
    assert XML is None or check_record(fl, XML)[0] == ["template_without_unit_provenance"]
    fl["facts"][0]["canon_byte_start"] += 1
    fl["facts"][0]["canon_byte_end"] += 1
    run("tier flipped to 'template' + shifted canonical range (must still be canonical-checked)", fl, True)
    pm = copy.deepcopy(real)
    pm["provenance"]["pmcid"] = "../x"
    run("PMCID '../x'", pm, True)
    pm2 = copy.deepcopy(real)
    pm2["provenance"]["pmcid"] = "PMC1234567890123"
    run("PMCID too long", pm2, True)
    st = copy.deepcopy(real)  # strip canonical markers, keep tier: must still be real-checked
    del st["provenance"]["pmcid"]
    st.pop("canonical_text_sha256", None)
    for f in st["facts"]:
        for k in [k for k in f if k.startswith("canon_")]:
            del f[k]
    run("tier 'real' with every canonical field stripped", st, True)
    unr = copy.deepcopy(real)
    unr["provenance"]["pmcid"] = "PMC1"
    run("pmcid with no cached XML (I/O error fails the record, does not abort)", unr, True)


if __name__ == "__main__":
    test_all()
    print("all negative controls rejected")
