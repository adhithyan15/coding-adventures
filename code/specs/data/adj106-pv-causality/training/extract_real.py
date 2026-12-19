"""extract_real.py -- deterministic Naranjo-item extraction from open-access case reports.

    python3 extract_real.py --xml-dir raw/epmc --out data

No model is involved.  A document yields item facts only if it prints a Naranjo item table
in which each item's answer is *stated in the row* (an explicit "Yes" / "No" / "Do not know"
cell, or the row's only non-empty cell under a Yes/No/Do-not-know column header).  The
quote of every fact is the table row as it appears in the canonical text
(``canon_tables.canonicalize``); its bytes are located in that text and re-verified with the
strict span check.

Admission rules, in order; a document that fails one is counted under that reason:

1. XML parses, no ``<!ENTITY``; ``<license>`` URL is cc by or cc by-sa (and not -nc/-nd);
   ``firstPublicationDate`` < 2026-07-01;
2. exactly one table has >= MIN_ITEMS recognisable Naranjo question rows (several tables
   would be several drug/event pairs sharing one text; we do not guess which is which);
3. if the table states a total, the total recomputed from the extracted answers must equal
   it (a mismatch means a column mis-alignment or a don't-know we misread: drop, never repair);
4. the extracted answers contain no duplicate item.

``meta.stated_total`` / ``meta.stated_category`` are the authors' own, kept for the benchmark
curator; items with answer "do not know" that have no value in our vocabulary produce no
fact and are listed in ``meta.item_answers``.
"""

from __future__ import annotations

import argparse
import collections
import gzip
import json
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "rulebook"))

import canon  # noqa: E402
import canon_tables  # noqa: E402
import naranjo  # noqa: E402
from common import PMCID_RE, PREDICATES, DataError, dumps, sha256_hex, verify_record, verify_span, xml_reject_reason  # noqa: E402

CUTOFF = "2026-07-01"
#: the Europe PMC search metadata (``raw/epmc/index.json``) a record's provenance copies; pinned per PMCID in
#: ``real_naranjo_stats.json`` (``provenance_metadata``) so ``verify_dataset.py`` can bind them with or without XML
INDEX_META_FIELDS = ("doi", "firstPublicationDate", "journal", "pubType", "title")
LICENCE_RE = re.compile(r"creativecommons\.org/licenses/(by|by-sa)/[0-9.]+", re.I)
MIN_ITEMS = 6

# Question recognisers, tried in this order (a placebo question must not be read as the
# rechallenge question, the "improve when ... administered" question must not be read as
# "appear after ... administered").
QUESTIONS: list[tuple[int, re.Pattern]] = [(n, re.compile(rx, re.I)) for n, rx in [
    (6, r"placebo"),
    (4, r"re-?appear|recur|re-?administ|re-?use\b|re-?introduc|re-?challeng|re-?expos|re-?institut"),
    (3, r"improv|resolv|discontinu|antagonist|de-?challeng"),
    (2, r"appear(?:ed)? after|occur(?:red)? after|after the (?:suspected )?drug|suspected drug|temporal"),
    (5, r"alternat|other cause|ruled out"),
    (7, r"toxic|blood|concentration|detected|drug level"),
    (8, r"dose|severe|worsen"),
    (9, r"similar reaction|same or similar|previous exposure|similar drug|exposed to similar"),
    (10, r"objective|confirmed"),
    (1, r"previous conclu|conclusive|conclusion report|previous report|literature|published"),
]]
LICENCE_TEXT_RE = re.compile(
    r"creative commons attribution(?:[- ]share ?alike)?(?: [0-9.]+)?(?: international)?"
    r"(?: licen[sc]e| \(cc[- ]by(?:-sa)?\))", re.I)
LICENCE_BAD_RE = re.compile(r"non-?\s?commercial|no-?\s?deriv|\bnc\b|\bnd\b", re.I)


def licence_ok(lic: str | None) -> bool:
    """True for cc by / cc by-sa only.  Accepts the licence URL, or (when an article prints
    only prose) the words "Creative Commons Attribution [ShareAlike] License" with no
    NonCommercial / NoDerivatives wording anywhere in the licence text."""
    if not lic:
        return False
    if LICENCE_RE.search(lic):
        return True
    return bool(LICENCE_TEXT_RE.search(lic)) and not LICENCE_BAD_RE.search(lic) and "creativecommons.org/licenses/by-n" not in lic


def case_typed(meta: dict) -> str | None:
    """How this article is known to be a case report: Europe PMC's ``pubType`` says so, or its
    title says "case" / "patient" (many case reports are typed ``research-article``)."""
    if "case" in (meta.get("pubType") or "").lower():
        return "pubType"
    if re.search(r"\b(case|cases|patient)\b", meta.get("title") or "", re.I):
        return "title"
    return None


YES_RE = re.compile(r"^(yes|y)\b", re.I)
NO_RE = re.compile(r"^(no|n)\b", re.I)
DK_RE = re.compile(r"^(do(?:es)? not know|don.?t know|dont know|unknown|not known|not done|n/?a|not applicable|unclear)", re.I)
INT_RE = re.compile(r"[-−–+]?\s*\d+")

#: answer -> fact value, per item predicate; ``dk`` has a value only for dechallenge/rechallenge
VALUE = {pred: {"yes": next(v for v, a in vmap.items() if a == "yes"),
                "no": next(v for v, a in vmap.items() if a == "no")} for _, pred, vmap in naranjo.ITEMS}
VALUE["dechallenge"]["dk"] = "not_done"
VALUE["rechallenge"]["dk"] = "not_done"


MAX_CELL = 500  # no genuine answer / question cell is longer; longer cells are cut before any regex runs


def answer_of(cell: str) -> str | None:
    # str.strip is linear; the earlier re.sub("^[...]+|[...]+$") was quadratic on long punctuation runs
    c = cell[:MAX_CELL].strip(" \t\r\n\u00a0()[].:;")
    if YES_RE.match(c):
        return "yes"
    if DK_RE.match(c):
        return "dk"
    if NO_RE.match(c):
        return "no"
    return None


def item_of(cell: str) -> int | None:
    low = cell[:MAX_CELL].lower()
    if len(low) < 12:  # a bare "1" or "Yes" is not a question
        return None
    for n, rx in QUESTIONS:
        if rx.search(low):
            return n
    return None


def parse_int(s: str) -> int | None:
    m = INT_RE.search(s.replace("\u2212", "-").replace("\u2013", "-"))
    return int(m.group().replace(" ", "")) if m else None


DK_WORD = re.compile(r"do(?:es)? not know|don.?t know|unknown|not done|not known", re.I)


def score_answer(points: dict[str, int | None], awarded: int) -> str | None:
    """Answer implied by an awarded score, or None when it is not unique.

    ``points`` are this row's printed point values under the Yes / No / Don't-know columns
    (e.g. item 2: yes +2, no -1, dk 0).  The awarded score names an answer only if exactly
    one column prints that value; on items where "no" and "don't know" both print 0 a
    score of 0 cannot tell them apart, so no answer is claimed.
    """
    hit = [k for k, v in points.items() if v == awarded]
    return hit[0] if len(hit) == 1 else None


def parse_table(rows: list[list[str]]) -> dict:
    """Parse one table (list of cell lists).

    Returns ``{items: {n: (row_idx, answer|None, method)}, total, dup}``.  Methods, in the
    order tried: ``word`` (an explicit Yes/No/Don't-know cell, or a parenthetical in the
    score cell such as "0 (do not know)"), ``mark`` (exactly one non-empty cell under a
    Yes/No/Don't-know header), ``score`` (the awarded score matches exactly one of the
    row's printed point values), else ``ambiguous_zero`` (answer None, no fact).
    """
    header: list[str] | None = None
    hcols: dict[int, str] = {}
    score_col = None
    for r in rows:
        cols = {j: a for j, c in enumerate(r) if (a := answer_of(c)) and len(c) <= 22}
        if len(cols) >= 2:
            header, hcols = r, cols
            score_col = next((j for j, c in enumerate(r) if re.search(r"score|points?", c, re.I)), None)
            ys = [j for j, a in cols.items() if a == "yes"]
            if "dk" not in cols.values() and ys and cols.get(ys[0] + 1) == "no" and ys[0] + 2 < len(r) \
                    and ys[0] + 2 != score_col:
                hcols[ys[0] + 2] = "dk"  # a mis-spelt "Don't know" header sitting right after Yes, No
            if score_col is None and max(hcols) + 1 < len(r):
                score_col = max(hcols) + 1  # an unlabelled column after the answer columns holds the awarded score
            break
    items: dict[int, tuple[int, str | None, str]] = {}
    dup: list[int] = []
    total = None
    for ri, r in enumerate(rows):
        if r is header:
            continue
        t = next((j for j, c in enumerate(r) if re.match(r"^\W*(?:total|overall)\b", c, re.I)), None)
        if t is not None:
            for c in [re.sub(r"^\W*(?:total|overall)\w*(?: naranjo)?(?: score)?", "", r[t], flags=re.I)] + r[t + 1:]:
                v = parse_int(c)
                if v is not None:
                    total = v
                    break
            continue
        q = next((i for i, c in enumerate(r) if item_of(c)), None)
        if q is None:
            continue
        n = item_of(r[q])
        ans, method = None, "ambiguous_zero"
        for j, c in enumerate(r[q + 1:], q + 1):  # (word)
            if header is not None and j in hcols and not answer_of(c):
                continue  # a point value under a Yes/No column is not an answer
            a = answer_of(c) if not (header is not None and j == score_col) else None
            if a is None and DK_WORD.search(c) and len(c) < 40:
                a = "dk"
            if a:
                ans, method = a, "word"
                break
        if ans is None and header is not None and len(r) == len(header):  # (mark)
            marked = [j for j in hcols if j != q and r[j].strip()]
            if len(marked) == 1:
                ans, method = hcols[marked[0]], "mark"
        if ans is None and header is not None and score_col is not None and len(r) == len(header):  # (score)
            pts = {hcols[j]: parse_int(r[j]) for j in hcols if parse_int(r[j]) is not None}
            aw = parse_int(r[score_col])
            if aw is not None and len(pts) == len(hcols) == 3:
                ans = score_answer(pts, aw)
                method = "score" if ans else "ambiguous_zero"
        if n in items:
            dup.append(n)
        items[n] = (ri, ans, method)
    return {"items": items, "total": total, "dup": dup}


def check_total(items: dict[int, tuple[int, str | None, str]]) -> int:
    ans = {n: "not_reported" for n in range(1, 11)}
    ans.update({n: a for n, (_, a, _m) in items.items() if a})
    return naranjo.score_of(ans)


def tables_of(xml: bytes) -> list[list[str]]:
    root = ET.fromstring(xml)
    out = []
    for tw in root.iter("table-wrap"):
        out.append(canon_tables._table_lines(tw))
    return out


def locate(raw: bytes, lines: list[str]) -> list[tuple[int, int] | None]:
    """Byte span of each table line in the canonical bytes, searched in order."""
    spans, cur = [], 0
    for ln in lines:
        b = ln.encode("utf-8")
        i = raw.find(b, cur)
        spans.append((i, i + len(b)) if i >= 0 else None)
        if i >= 0:
            cur = i + len(b)
    return spans


def extract_doc(pm: str, xml: bytes, meta: dict, log: collections.Counter) -> dict | None:
    if not PMCID_RE.fullmatch(pm):
        log["bad_pmcid"] += 1
        return None
    why = xml_reject_reason(xml)
    if why:
        log[why] += 1
        return None
    try:
        lic = canon.license_of(xml)
        text = canon_tables.canonicalize(xml)
        tabs = tables_of(xml)
    except (ET.ParseError, RecursionError):  # malformed or absurdly deep XML: this document only
        log["xml_parse_error"] += 1
        return None
    if not licence_ok(lic):  # by / by-sa only (never -nc, -nd)
        log["licence_rejected"] += 1
        return None
    if not (meta.get("firstPublicationDate") or "9999") < CUTOFF:
        log["not_before_cutoff"] += 1
        return None
    if not case_typed(meta):
        log["not_typed_case_report"] += 1
        return None
    raw = text.encode("utf-8")
    cands = []
    for lines in tabs:
        cap = lines[0].startswith("Table:")
        body = lines[1:] if cap else lines
        rows = [ln.split(" | ") for ln in body]
        p = parse_table(rows)
        if len(p["items"]) >= MIN_ITEMS:  # rows recognised as Naranjo questions (answered or not)
            cands.append((lines, body, rows, p))
    if not cands:
        log["no_item_table"] += 1
        return None
    if len(cands) > 1:
        log["multiple_item_tables"] += 1
        return None
    lines, body, rows, p = cands[0]
    if p["dup"]:
        log["duplicate_item_rows"] += 1
        return None
    computed = check_total(p["items"])
    if not any(a for _, a, _m in p["items"].values()):
        log["table_states_no_answers"] += 1  # a blank scale: question text and point values, no answers
        return None
    if p["total"] is None:
        # Without the authors' total there is no independent check that the columns were read
        # correctly (a "Yes" under "Alternative causes ruled out?" flips item 5), so we do not label.
        log["no_total_to_verify"] += 1
        return None
    if p["total"] != computed:
        log["total_mismatch"] += 1
        return None
    spans = locate(raw, body)
    facts = []
    item_answers = {}
    for n, (ri, ans, method) in sorted(p["items"].items()):
        pred = naranjo.ITEMS[n - 1][1]
        item_answers[str(n)] = {"answer": ans, "method": method}
        val = VALUE[pred].get(ans) if ans else None
        if val is None:
            continue
        sp = spans[ri]
        if sp is None or not verify_span(raw, sp[0], sp[1], body[ri]):
            log["span_not_located"] += 1
            return None
        facts.append({"id": f"f{len(facts)}", "predicate": pred, "polarity": "present", "value": val,
                      "quote": body[ri], "byte_start": sp[0], "byte_end": sp[1]})
    if not all(f["predicate"] in PREDICATES for f in facts):
        raise DataError(f"{pm}: predicate outside the vocabulary")
    if not facts:
        log["table_states_no_answers"] += 1
        return None
    h = int(sha256_hex(f"adj106-split:{pm}".encode())[:8], 16) % 100
    r = {"id": f"real-{pm}", "tier": "real_naranjo", "split": "test" if h < 15 else "validation" if h < 30 else "train",
         "text": text, "text_sha256": sha256_hex(raw), "facts": facts,
         "meta": {"item_answers": item_answers, "stated_total": p["total"], "computed_total": computed,
                  "total_checked": p["total"] is not None, "n_items": len(p["items"])},
         "provenance": {"kind": "real_report", "pmcid": pm, "doi": meta.get("doi"), "title": meta.get("title"),
                        "journal": meta.get("journal"), "pubType": meta.get("pubType"),
                        "firstPublicationDate": meta.get("firstPublicationDate"),
                        "licence_text": (lic or "")[:300], "case_typed_by": case_typed(meta),
                        "xml_sha256": sha256_hex(xml), "canonicalizer": "canon_tables.canonicalize",
                        "canon_py_sha256": sha256_hex(Path(canon.__file__).read_bytes()),
                        "canonical_text_sha256": sha256_hex(raw)}}
    if verify_record(r):
        raise DataError(f"{pm}: {verify_record(r)}")
    return r


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--xml-dir", required=True)
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    xd, out = Path(a.xml_dir), Path(a.out)
    index = json.loads((xd / "index.json").read_text())
    log: collections.Counter = collections.Counter()
    recs = []
    for pm, meta in sorted(index["docs"].items()):
        log["docs_seen"] += 1
        if not isinstance(pm, str) or not PMCID_RE.fullmatch(pm) or not isinstance(meta, dict) \
                or not PMCID_RE.fullmatch(str(meta.get("pmcid", ""))):
            log["bad_pmcid_in_index"] += 1  # validated before it is ever joined into a path
            continue
        try:
            xml = (xd / f"{pm}.xml").read_bytes()
        except OSError:
            log["io_error"] += 1
            continue
        r = extract_doc(pm, xml, meta, log)
        if r:
            recs.append(r)
    redactions = 0
    for r in recs:
        redactions += len(canon_tables.EMAIL_RE.findall(canon_tables.canonicalize_unredacted(
            (xd / f"{r['provenance']['pmcid']}.xml").read_bytes())))
    out.mkdir(parents=True, exist_ok=True)
    with gzip.GzipFile(out / "real_naranjo.jsonl.gz", "wb", mtime=0) as gz:
        for r in recs:
            gz.write((dumps(r) + "\n").encode("utf-8"))
    per = collections.Counter(f["predicate"] + "/" + f["value"] for r in recs for f in r["facts"])
    st = {"docs_seen": log["docs_seen"], "admitted": len(recs),
          "rejections": {k: v for k, v in sorted(log.items()) if k != "docs_seen"},
          "methods": dict(collections.Counter(m["method"] for r in recs for m in r["meta"]["item_answers"].values())),
          "per_predicate": dict(sorted(per.items())), "facts": sum(per.values()),
          "per_split": dict(collections.Counter(r["split"] for r in recs)),
          "total_checked": sum(r["meta"]["total_checked"] for r in recs),
          "n_items_hist": dict(sorted(collections.Counter(r["meta"]["n_items"] for r in recs).items())),
          "email_redactions": redactions, "canonical_text_sha256": {r["provenance"]["pmcid"]: r["text_sha256"] for r in recs},
          "candidates_in_index": len(index.get("candidates", {})),
          "queries": index.get("queries"), "failed_queries": index.get("failed_queries", {}),
          "index_rejected": collections.Counter(
              v.split(":")[0] for k, v in index.get("rejected", {}).items() if k not in index["docs"]),
          "ids": [r["id"] for r in recs],
          "provenance_metadata": {r["provenance"]["pmcid"]: {k: r["provenance"][k] for k in INDEX_META_FIELDS}
                                  for r in recs}}
    (out / "real_naranjo_stats.json").write_text(json.dumps(st, indent=1, sort_keys=True) + "\n")
    print(json.dumps({k: st[k] for k in ("docs_seen", "admitted", "rejections", "facts", "total_checked")}))


if __name__ == "__main__":
    main()
