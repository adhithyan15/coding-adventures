"""remap_real.py -- re-anchor real-tier labels into phase 0's canonical text.

Labels were first made against an *excerpt* canonicalized by ``common.canonicalize``.
Phase 0 owns the canonical form of a document (``../canon.py``: one text per XML,
the thing its MANIFEST/TRAIN_POOL hashes refer to).  This script rebuilds that
text from the cached XML and moves every fact's byte range into it.

Rules (deterministic, no model):
* the XML's sha256 must equal the TRAIN_POOL.json entry, and the rebuilt canonical
  text's sha256 must equal the pool's ``canonical_text_sha256`` -- otherwise the
  whole document is rejected;
* the excerpt start is the first occurrence of the excerpt's opening 60 bytes;
* a quote is searched for at or after the excerpt start.  If it occurs k times
  inside the excerpt, the original fact is the j-th of them (by its excerpt-local
  offset) and is mapped to the j-th occurrence in the canonical text;
* a fact whose quote is absent, or whose j-th occurrence does not exist, is DROPPED
  and logged (phase 0 strips and joins whitespace differently, e.g. paragraph breaks
  inside an excerpt quote).

Output keeps the excerpt-local ranges (``byte_start``/``byte_end`` into ``text``) and
adds ``canon_byte_start``/``canon_byte_end`` into the phase-0 canonical text.

    python3 remap_real.py --real real.jsonl --pool ../TRAIN_POOL.json --xml-dir DIR \\
        --out data/real.jsonl --log data/real_remap_log.json
"""

from __future__ import annotations

import argparse
import json
import re
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import canon as phase0  # noqa: E402  (phase 0's canonicalizer, imported unchanged)

from common import sha256_hex  # noqa: E402

OK_LICENSES = {"cc by", "cc by-sa"}


def attribution(xml_bytes: bytes, entry: dict) -> str:
    """CC-BY style credit line, from the article's own metadata."""
    if b"<!ENTITY" in xml_bytes:
        raise ValueError("entity declaration rejected")
    root = ET.fromstring(re.sub(rb"<!DOCTYPE[^>\[]*(\[.*?\])?\s*>", b"", xml_bytes, flags=re.S))
    names = []
    for c in root.iter("contrib"):
        if c.get("contrib-type") == "author":
            sn, gn = c.findtext(".//surname"), c.findtext(".//given-names")
            if sn:
                names.append(f"{sn} {''.join(w[0] for w in (gn or '').split())}".strip())
    title = re.sub(r"\s+", " ", "".join(root.find(".//article-title").itertext())).strip()
    journal = root.findtext(".//journal-title") or ""
    year = entry["first_publication_date"][:4]
    who = ", ".join(names[:3]) + (" et al." if len(names) > 3 else "")
    who = who or "Authors: see the DOI (not present in the cached XML)"
    return (f"{who}: {title}. {journal} ({year}). doi:{entry['doi']}, {entry['pmcid']}. "
            f"Licence: {entry['license'].upper()}. Changes: presentation excerpt, quote-level labels added.")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--real", required=True)
    ap.add_argument("--pool", required=True)
    ap.add_argument("--xml-dir", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--log", required=True)
    a = ap.parse_args()
    pool = {e["pmcid"]: e for e in json.loads(Path(a.pool).read_text())["records"]}
    log = {"docs_in": 0, "docs_rejected": [], "facts_in": 0, "anchored": 0,
           "anchored_by_ordinal_among_repeats": 0, "dropped": [], "licence_rejected": []}
    out = []
    for ln in open(a.real):
        r = json.loads(ln)
        log["docs_in"] += 1
        pm = r["provenance"]["pmcid"]
        e = pool.get(pm)
        if e is None:
            log["docs_rejected"].append({"pmcid": pm, "why": "not_in_pool"})
            continue
        if e["license"] not in OK_LICENSES:
            log["licence_rejected"].append({"pmcid": pm, "licence": e["license"]})
            continue
        if not re.fullmatch(r"PMC[0-9]{1,10}", pm):
            log["docs_rejected"].append({"pmcid": pm, "why": "bad_pmcid"})
            continue
        try:
            xml = (Path(a.xml_dir) / f"{pm}.xml").read_bytes()
        except OSError as ex:
            log["docs_rejected"].append({"pmcid": pm, "why": f"io:{ex.__class__.__name__}"})
            continue
        if b"<!ENTITY" in xml:
            log["docs_rejected"].append({"pmcid": pm, "why": "entity_declaration"})
            continue
        if sha256_hex(xml) != e["xml_sha256"]:
            log["docs_rejected"].append({"pmcid": pm, "why": "xml_sha256_mismatch"})
            continue
        ctext = phase0.canonicalize(xml)
        cb = ctext.encode()
        if sha256_hex(cb) != e["canonical_text_sha256"]:
            log["docs_rejected"].append({"pmcid": pm, "why": "canonical_sha256_mismatch"})
            continue
        eb = r["text"].encode()
        start = cb.find(eb[:60])
        if start < 0:
            log["docs_rejected"].append({"pmcid": pm, "why": "excerpt_start_not_found"})
            continue
        facts = []
        for f in r["facts"]:
            log["facts_in"] += 1
            q = f["quote"].encode()
            local = [i for i in range(len(eb)) if eb.startswith(q, i)]
            j = local.index(f["byte_start"]) if f["byte_start"] in local else None
            canon_occ, i = [], cb.find(q, start)
            while i != -1 and len(canon_occ) <= (j or 0):
                canon_occ.append(i)
                i = cb.find(q, i + 1)
            if j is None or j >= len(canon_occ):
                log["dropped"].append({"pmcid": pm, "predicate": f["predicate"], "quote": f["quote"],
                                       "why": "quote_not_found_at_or_after_excerpt_start"
                                       if not canon_occ else "ordinal_occurrence_missing"})
                continue
            if len(local) > 1:
                log["anchored_by_ordinal_among_repeats"] += 1
            s = canon_occ[j]
            facts.append({**f, "canon_byte_start": s, "canon_byte_end": s + len(q)})
            log["anchored"] += 1
        # Rebase: the excerpt made by common.canonicalize contains text phase 0 drops
        # (figure/table captions) and joins paragraphs with a blank line, so it is not a
        # slice of phase 0's text.  Replace it by the canonical slice itself, so that
        #   text == canonical[excerpt_start : excerpt_start + len(text)]   and
        #   canon_byte_start == excerpt_start + byte_start    (both are checkable).
        end = min(len(cb), start + len(eb.replace(b"\n\n", b"\n")))
        end = max(end, max((f["canon_byte_end"] for f in facts), default=end))
        nxt = [i for i in (cb.find(b"\n", end), cb.find(b". ", end) + 1 if cb.find(b". ", end) >= 0 else -1)
               if i >= 0]
        end = min(nxt) if nxt else len(cb)
        newtext = cb[start:end]
        r["legacy_excerpt_text_sha256"] = r["text_sha256"]
        r["text"] = newtext.decode()
        r["text_sha256"] = sha256_hex(newtext)
        r["canonicalizer"] = "adj105-phase0-canon.py"
        for f in facts:
            f["legacy_byte_start"], f["legacy_byte_end"] = f["byte_start"], f["byte_end"]
            f["byte_start"], f["byte_end"] = f["canon_byte_start"] - start, f["canon_byte_end"] - start
        r["facts"] = facts
        r["excerpt_start_in_canonical"] = start
        r["canonical_text_sha256"] = e["canonical_text_sha256"]
        r["provenance"]["canonical_text_sha256"] = e["canonical_text_sha256"]
        r["provenance"]["phase0_canonicalizer_sha256"] = json.loads(Path(a.pool).read_text())["canonicalizer_sha256"]
        r["provenance"]["licence"] = e["license"]
        r["provenance"]["doi"] = e["doi"]
        r["provenance"]["attribution"] = attribution(xml, e)
        if facts:
            out.append(r)
        else:
            log["docs_rejected"].append({"pmcid": pm, "why": "no_fact_survived_remap"})
    with open(a.out, "w") as fh:
        for r in out:
            fh.write(json.dumps(r, ensure_ascii=False, sort_keys=True) + "\n")
    log["docs_out"] = len(out)
    log["facts_out"] = sum(len(r["facts"]) for r in out)
    Path(a.log).write_text(json.dumps(log, indent=1, ensure_ascii=False) + "\n")
    print(json.dumps({k: (v if not isinstance(v, list) else len(v)) for k, v in log.items()}))


if __name__ == "__main__":
    main()
