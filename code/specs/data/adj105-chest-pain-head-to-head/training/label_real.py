"""label_real.py -- two-teacher, quote-verified labels for real case reports.

Input is ONLY the phase-0 training pool (``TRAIN_POOL.json`` and its JATS XML,
pre-2026-07 PMC case reports).  This script never touches test cases.

Pipeline (each step is a sub-command so a pass can be resumed after a crash;
the CPU is shared, so one model is resident at a time):

    sections   deterministic: XML -> presentation text -> canonical text
    extract    one teacher over every document (constrained JSON), raw outputs kept
    combine    verify every quote against the canonical bytes, then keep a fact
               only if BOTH teachers extracted the same predicate+polarity with
               overlapping verified spans; log the disagreements

Section heuristic (logged per document, rule "extract only the presentation part")
---------------------------------------------------------------------------------
Case reports are loosely structured.  We walk the body's top-level ``<sec>``
elements and keep those whose title matches PRESENT_RE (case presentation,
case report, history, clinical findings ...) and stop at the first title that
matches STOP_RE (discussion, conclusion, treatment, follow-up ...).  If no
section title matches we fall back, in order, to the abstract's "case" part and
then to the first paragraphs of the body.  The text is capped at MAX_CHARS at
a sentence boundary; the method, the titles used and the byte lengths are
written to ``sections.jsonl``.

What counts as the *same* text for both teachers and for the verifier is the
canonical string, byte for byte, with the canonicalizer id and the sha256 in
every record.
"""

from __future__ import annotations

import argparse
import importlib
import json
import re
import sys
import time
import xml.etree.ElementTree as ET
from pathlib import Path

from common import (
    CANONICALIZER_ID,
    SCHEMA,
    agree,
    canonicalize,
    clean_facts,
    sanity_reject,
    sha256_hex,
)

MAX_CHARS = 1800
PRESENT_RE = re.compile(
    r"case (presentation|report|description|summary|history|study|details)|^case$|presentation|"
    r"patient (information|history|presentation)|clinical (presentation|history|findings|course)|"
    r"history|chief complaint|^cases?\b", re.I)
STOP_RE = re.compile(
    r"discussion|conclusion|literature|treatment|management|therapy|outcome|follow[- ]?up|"
    r"diagnos|investigation|intervention|references|acknowledg|consent|introduction|background|"
    r"timeline|declaration|funding|competing", re.I)
SKIP_TAGS = {"xref", "fig", "table-wrap", "table", "supplementary-material", "graphic", "label",
             "disp-formula", "inline-formula"}


def _text(el: ET.Element) -> str:
    """Visible text of an element, dropping citations/figures/tables."""
    out: list[str] = []

    def walk(e: ET.Element) -> None:
        if e.tag in SKIP_TAGS:
            if e.tail:
                out.append(e.tail)
            return
        if e.text:
            out.append(e.text)
        for c in e:
            walk(c)
        if e.tail:
            out.append(e.tail)

    if el.text:
        out.append(el.text)
    for c in el:
        walk(c)
    return "".join(out)


def parse_jats(xml_bytes: bytes) -> ET.Element:
    # Strip any DOCTYPE so no entity can be declared (stdlib expat has no
    # network access, but billion-laughs style expansion needs a DTD).
    if b"<!ENTITY" in xml_bytes:
        raise ET.ParseError("entity declaration rejected")
    s = re.sub(rb"<!DOCTYPE[^>\[]*(\[.*?\])?\s*>", b"", xml_bytes, flags=re.S)
    return ET.fromstring(s)


def _paras(sec: ET.Element) -> str:
    ps = [re.sub(r"\s+", " ", _text(p)).strip() for p in sec.iter("p")]
    return "\n\n".join(p for p in ps if p)


def _cap_sentences(text: str, limit: int) -> str:
    if len(text) <= limit:
        return text
    cut = text[:limit]
    m = list(re.finditer(r"[.!?](\s|$)", cut))
    return cut[: m[-1].end()].strip() if m else cut.strip()


def presentation_text(root: ET.Element) -> tuple[str, dict]:
    """Deterministically choose the presentation part of a case report."""
    log: dict = {"method": None, "sections": []}
    body = root.find(".//body")
    parts: list[str] = []
    if body is not None:
        for sec in body.findall("sec"):
            title = re.sub(r"\s+", " ", _text(sec.find("title")) if sec.find("title") is not None else "").strip()
            if STOP_RE.search(title) and not PRESENT_RE.search(title):
                if parts:
                    break
                continue
            if PRESENT_RE.search(title):
                parts.append(_paras(sec))
                log["sections"].append(title)
        if parts:
            log["method"] = "titled_sections"
    if not parts:
        ab = root.find(".//abstract")
        if ab is not None:
            t = _paras(ab)
            if t:
                parts.append(t)
                log["method"] = "abstract"
    if not parts and body is not None:
        paras = [re.sub(r"\s+", " ", _text(p)).strip() for p in body.iter("p")]
        parts.append("\n\n".join(p for p in paras[:4] if p))
        log["method"] = "first_paragraphs"
    text = "\n\n".join(p for p in parts if p)
    log["raw_chars"] = len(text)
    return _cap_sentences(text, MAX_CHARS), log


def load_canonicalizer(spec: str | None):
    if not spec:
        return canonicalize, CANONICALIZER_ID
    mod, fn = spec.split(":")
    return getattr(importlib.import_module(mod), fn), spec


def pool_entries(pool_json: Path) -> list[dict]:
    """Tolerant reader: the pool is a list, or a dict holding a list, of entries
    that name a PMCID (and possibly an xml path)."""
    data = json.loads(pool_json.read_text())
    if isinstance(data, dict):
        for k in ("records", "cases", "pool", "articles", "entries", "items"):
            if isinstance(data.get(k), list):
                data = data[k]
                break
    out = []
    for e in data:
        if isinstance(e, str):
            e = {"pmcid": e}
        pm = e.get("pmcid") or e.get("PMCID") or e.get("pmc") or e.get("id")
        if pm is None:
            continue
        pm = str(pm)
        pm = pm if pm.upper().startswith("PMC") else "PMC" + pm
        out.append({**e, "pmcid": pm.upper()})
    return sorted(out, key=lambda e: e["pmcid"])


PMCID_RE = re.compile(r"PMC[0-9]{1,10}")


def find_xml(xml_dir: Path, entry: dict) -> Path | None:
    if not PMCID_RE.fullmatch(entry["pmcid"]):
        return None
    for key in ("xml_path", "xml", "path", "file"):
        if entry.get(key):
            p = Path(entry[key])
            if p.exists():
                return p
            if (xml_dir / p.name).exists():
                return xml_dir / p.name
    for name in (f"{entry['pmcid']}.xml", f"{entry['pmcid'][3:]}.xml", f"PMC{entry['pmcid'][3:]}.nxml"):
        if (xml_dir / name).exists():
            return xml_dir / name
    return None


# ---------------------------------------------------------------------------
def cmd_sections(a) -> None:
    canon_fn, canon_id = load_canonicalizer(a.canonicalizer)
    entries = pool_entries(Path(a.pool))
    n_ok = 0
    with open(a.out, "w") as fo:
        for e in entries:
            p = find_xml(Path(a.xml_dir), e)
            rec = {"pmcid": e["pmcid"], "canonicalizer": canon_id}
            if p is None:
                rec["error"] = "xml_not_found"
            else:
                try:
                    raw = p.read_bytes()
                    text, log = presentation_text(parse_jats(raw))
                    canon = canon_fn(text)
                    rec.update(log=log, xml_sha256=sha256_hex(raw), text=canon,
                               text_sha256=sha256_hex(canon.encode()), n_bytes=len(canon.encode()),
                               pool={k: e.get(k) for k in ("doi", "pmid", "first_publication_date", "license",
                                                           "xml_sha256", "canonical_text_sha256")})
                    if e.get("xml_sha256") and e["xml_sha256"] != rec["xml_sha256"]:
                        rec["error"] = "xml_sha256_mismatch_with_pool"
                    elif len(canon) < 200:
                        rec["error"] = "presentation_too_short"
                    else:
                        n_ok += 1
                except (ET.ParseError, OSError) as ex:
                    rec["error"] = f"parse: {ex}"
            fo.write(json.dumps(rec, ensure_ascii=False) + "\n")
    print(f"{len(entries)} pool entries, {n_ok} usable presentation texts -> {a.out}")


def cmd_extract(a) -> None:
    from llm import TEACHERS, Teacher, runtime_versions

    docs = [json.loads(ln) for ln in open(a.sections)]
    docs = [d for d in docs if "error" not in d]
    if a.licenses:  # only text whose licence permits reuse as training data
        ok_lic = {x.strip() for x in a.licenses.split(",")}
        docs = [d for d in docs if (d.get("pool") or {}).get("license") in ok_lic]
    done = set()
    if Path(a.out).exists():
        done = {json.loads(ln)["pmcid"] for ln in open(a.out)}
    # A fixed pseudo-random order (sha256 of the PMCID) so that a time-limited run
    # labels an unbiased subset, and both teachers visit the same documents.
    docs.sort(key=lambda d: sha256_hex(d["pmcid"].encode()))
    todo = [d for d in docs if d["pmcid"] not in done][: a.max_docs]
    T = Teacher(TEACHERS[a.teacher]).load(verify_sha=not a.skip_sha_check)
    rv = runtime_versions()
    t0 = time.time()
    with open(a.out, "a") as fo:
        for i, d in enumerate(todo):
            if a.budget_min and (time.time() - t0) / 60 > a.budget_min:
                print("time budget reached")
                break
            r = T.extract(d["text"])
            fo.write(json.dumps({"pmcid": d["pmcid"], "text_sha256": d["text_sha256"], **r,
                                 "runtime": rv}, ensure_ascii=False) + "\n")
            fo.flush()
            print(f"[{a.teacher} {i + 1}/{len(todo)}] {d['pmcid']} facts={len(r['facts'])} "
                  f"{r['usage']} err={r['error']}", flush=True)
    print(json.dumps(T.tokens_per_sec()))


def cmd_combine(a) -> None:
    docs = {d["pmcid"]: d for d in map(json.loads, open(a.sections)) if "error" not in d}
    ra = {r["pmcid"]: r for r in map(json.loads, open(a.teacher_a))}
    rb = {r["pmcid"]: r for r in map(json.loads, open(a.teacher_b))}
    stats = {"docs_both": 0, "facts_A_raw": 0, "facts_B_raw": 0, "quote_fail_A": 0, "quote_fail_B": 0,
             "facts_A_verified": 0, "facts_B_verified": 0, "kept": 0, "disagree": 0,
             "docs_with_kept": 0, "agreed_but_rule_rejected": 0, "unparseable_A": 0, "unparseable_B": 0}
    examples, audit, dis_log = [], [], []
    for pm in sorted(set(ra) & set(rb) & set(docs)):
        d, A, B = docs[pm], ra[pm], rb[pm]
        canon = d["text"].encode()
        if sha256_hex(canon) != d["text_sha256"] or A["text_sha256"] != d["text_sha256"] \
                or B["text_sha256"] != d["text_sha256"]:
            continue  # a teacher saw a different text: never mix
        stats["docs_both"] += 1
        okA, badA = clean_facts(A["facts"], canon)
        okB, badB = clean_facts(B["facts"], canon)
        stats["facts_A_raw"] += len(A["facts"])
        stats["facts_B_raw"] += len(B["facts"])
        stats["quote_fail_A"] += len(badA)
        stats["quote_fail_B"] += len(badB)
        stats["facts_A_verified"] += len(okA)
        stats["facts_B_verified"] += len(okB)
        stats["unparseable_A"] += bool(A["error"])
        stats["unparseable_B"] += bool(B["error"])
        kept0, dis = agree(okA, okB)
        kept = []
        for k in kept0:
            why = sanity_reject(k["p"], k["n"], canon[k["start"]:k["end"]].decode())
            if why:
                stats["agreed_but_rule_rejected"] += 1
                dis.append({"teacher": "A+B", "p": k["p"], "n": k["n"], "rule_rejected": why,
                            "q": canon[k["start"]:k["end"]].decode()})
            else:
                kept.append(k)
        facts = []
        for k in kept:
            facts.append({"predicate": k["p"], "polarity": k["n"],
                          "quote": canon[k["start"]:k["end"]].decode(),
                          "byte_start": k["start"], "byte_end": k["end"],
                          "span_teacher_A": k["span_a"], "span_teacher_B": k["span_b"]})
        stats["kept"] += len(facts)
        stats["disagree"] += len(dis) - sum(1 for x in dis if x["teacher"] == "A+B")
        stats["docs_with_kept"] += bool(facts)
        rec = {"id": f"real-{pm}", "tier": "real", "text": d["text"], "text_sha256": d["text_sha256"],
               "canonicalizer": d["canonicalizer"], "facts": facts,
               "meta": {"section_log": d["log"], "n_facts": len(facts), "n_disagreements": len(dis)},
               "provenance": {"kind": "real_report", "pmcid": pm, "xml_sha256": d["xml_sha256"],
                              "pool": d.get("pool"), "excerpt": "presentation section, see meta.section_log",
                              "canonical_text_sha256": d["text_sha256"],
                              "teachers": [A["provenance"], B["provenance"]],
                              "runtime": A["runtime"], "vocabulary_sha256": SCHEMA["vocabulary_source_sha256"]}}
        examples.append(rec)
        audit.append({"id": rec["id"], "raw_A": A["raw"], "raw_B": B["raw"], "quote_fail_A": badA,
                      "quote_fail_B": badB})
        dis_log.append({"id": rec["id"], "disagreements": dis})
    with open(a.out, "w") as fo:
        for r in examples:
            fo.write(json.dumps(r, ensure_ascii=False, sort_keys=True) + "\n")
    Path(a.audit).write_text("\n".join(json.dumps(x, ensure_ascii=False) for x in audit) + "\n")
    Path(a.disagreements).write_text("\n".join(json.dumps(x, ensure_ascii=False) for x in dis_log) + "\n")
    tot_ver = stats["facts_A_verified"] + stats["facts_B_verified"]
    stats["quote_fail_rate_A"] = round(stats["quote_fail_A"] / max(1, stats["facts_A_raw"]), 4)
    stats["quote_fail_rate_B"] = round(stats["quote_fail_B"] / max(1, stats["facts_B_raw"]), 4)
    # agreement = matched pairs / mean verified facts per teacher (Dice-style)
    stats["agreement_rate"] = round(2 * (stats["kept"] + stats["agreed_but_rule_rejected"]) / max(1, tot_ver), 4)
    print(json.dumps(stats, indent=1))
    Path(a.stats).write_text(json.dumps(stats, indent=1))


def main() -> None:
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("sections")
    s.add_argument("--pool", required=True)
    s.add_argument("--xml-dir", required=True)
    s.add_argument("--out", required=True)
    s.add_argument("--canonicalizer", default=None)
    e = sub.add_parser("extract")
    e.add_argument("--teacher", choices=["A", "B"], required=True)
    e.add_argument("--sections", required=True)
    e.add_argument("--out", required=True)
    e.add_argument("--max-docs", type=int, default=10**9)
    e.add_argument("--budget-min", type=float, default=0)
    e.add_argument("--skip-sha-check", action="store_true", help="skip the GGUF sha256 check (default: verify)")
    e.add_argument("--licenses", default=None, help='comma list, e.g. "cc by,cc by-sa"')
    c = sub.add_parser("combine")
    c.add_argument("--sections", required=True)
    c.add_argument("--teacher-a", required=True)
    c.add_argument("--teacher-b", required=True)
    c.add_argument("--out", required=True)
    c.add_argument("--audit", required=True)
    c.add_argument("--disagreements", required=True)
    c.add_argument("--stats", required=True)
    a = ap.parse_args()
    {"sections": cmd_sections, "extract": cmd_extract, "combine": cmd_combine}[a.cmd](a)


if __name__ == "__main__":
    sys.exit(main())
